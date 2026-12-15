//! Master volume follows the default output or the isolated app's temporary sink.
//! Keep pactl off the GUI, pairing and audio threads.
use super::{command, pulse, Result, OUTPUT};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const NORMAL: u32 = 65_536; // PA_VOLUME_NORM

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(Default))]
pub(super) struct Volume {
    channels: Vec<u32>,
    muted: bool,
}

impl Volume {
    pub(super) fn read(name: &str) -> Result<Self> {
        Self::from_sinks(&Self::sinks()?, name)
    }

    fn sinks() -> Result<serde_json::Value> {
        let json = pulse(&["--format=json", "list", "sinks"])?;
        serde_json::from_str(&json).map_err(|e| format!("Could not read audio outputs: {e}"))
    }

    fn from_sinks(sinks: &serde_json::Value, name: &str) -> Result<Self> {
        sinks
            .as_array()
            .and_then(|all| all.iter().find(|s| s["name"] == name))
            .and_then(Self::parse)
            .ok_or_else(|| format!("Could not read volume of {name}"))
    }

    fn parse(sink: &serde_json::Value) -> Option<Self> {
        // The JSON object may be sorted differently from the server's channel map.
        let channels: Vec<_> = sink["channel_map"]
            .as_str()?
            .split(',')
            .map(|channel| u32::try_from(sink["volume"][channel.trim()]["value"].as_u64()?).ok())
            .collect::<Option<_>>()?;
        Some(Self {
            channels,
            muted: sink["mute"].as_bool()?,
        })
    }

    fn peak(&self) -> u32 {
        self.channels.iter().copied().max().unwrap_or_default()
    }

    pub(super) fn percent(&self) -> u8 {
        if self.muted {
            return 0;
        }
        ((u64::from(self.peak()) * 100 + u64::from(NORMAL / 2)) / u64::from(NORMAL))
            .min(u64::from(u8::MAX)) as u8
    }

    fn scaled(&self, peak: u32) -> Vec<u32> {
        let old = u64::from(self.peak());
        if old == 0 {
            return vec![peak; self.channels.len()];
        }
        self.channels
            .iter()
            .map(|&v| ((u64::from(v) * u64::from(peak) + old / 2) / old) as u32)
            .collect()
    }

    fn stereo(&self) -> Vec<u32> {
        if self.channels.len() == 2 {
            self.channels.clone()
        } else {
            vec![self.peak(); 2]
        }
    }

    fn set_channels(name: &str, channels: &[u32]) -> Result<()> {
        let raw: Vec<_> = channels.iter().map(u32::to_string).collect();
        let mut args = vec!["set-sink-volume", name];
        args.extend(raw.iter().map(String::as_str));
        pulse(&args).map(|_| ())
    }

    fn mute(name: &str, muted: bool) -> Result<()> {
        pulse(&["set-sink-mute", name, if muted { "1" } else { "0" }]).map(|_| ())
    }

    fn adjust(&self, name: &str, percent: u8) -> Result<()> {
        let peak = (u32::from(percent) * NORMAL + 50) / 100;
        Self::set_channels(name, &self.scaled(peak))?;
        if self.muted && percent > 0 {
            Self::mute(name, false)?;
        }
        Ok(())
    }

    pub(super) fn initialise(&self, name: &str) -> Result<()> {
        Self::set_channels(name, &self.stereo())?;
        Self::mute(name, self.muted)
    }

    pub(super) fn restore(&self, temporary: &str, previous: &str) -> Result<()> {
        // pactl already returns every sink. Compare both devices in one snapshot.
        let sinks = Self::sinks()?;
        let last = Self::from_sinks(&sinks, temporary)?;
        let change_channels = last.channels != self.stereo();
        if !change_channels && last.muted == self.muted {
            return Ok(());
        }
        // Don't undo explicit changes to the physical device during playback.
        let current = Self::from_sinks(&sinks, previous)?;
        let change_mute = last.muted != self.muted && current.muted == self.muted;
        if change_mute && last.muted {
            Self::mute(previous, true)?;
        }
        if change_channels && current.channels == self.channels {
            let channels = if current.channels.len() == 2 {
                last.channels
            } else {
                current.scaled(last.peak())
            };
            Self::set_channels(previous, &channels)?;
        }
        if change_mute && !last.muted {
            Self::mute(previous, false)?;
        }
        Ok(())
    }
}

struct State {
    percent: tokio::sync::watch::Sender<u8>,
    selective: bool,
    pending: Option<(u8, bool)>,
    wake: Option<mpsc::SyncSender<()>>,
}

impl State {
    fn publish(&self, percent: u8) {
        self.percent
            .send_if_modified(|last| std::mem::replace(last, percent) != percent);
    }
}

#[derive(Clone)]
pub struct Master(Arc<Mutex<State>>, tokio::sync::watch::Receiver<u8>);

impl Default for Master {
    fn default() -> Self {
        let (percent, changes) = tokio::sync::watch::channel(100);
        Self(
            Arc::new(Mutex::new(State {
                percent,
                selective: false,
                pending: None,
                wake: None,
            })),
            changes,
        )
    }
}

impl Master {
    pub fn changes(&self) -> &tokio::sync::watch::Receiver<u8> {
        &self.1
    }

    pub fn get(&self) -> u8 {
        *self.changes().borrow()
    }

    pub fn set(&self, percent: u8) {
        self.edit(percent, None);
    }

    pub fn set_streaming(&self, percent: u8) {
        // A phone may be marked as streaming while its worker is still
        // starting. Its edits belong to the requested capture source.
        let selective = super::application::SELECTED.lock().unwrap().is_some();
        self.edit(percent, Some(selective));
    }

    fn edit(&self, percent: u8, streaming: Option<bool>) {
        let mut state = self.0.lock().unwrap();
        let percent = percent.min(100);
        state.publish(percent);
        state.pending = Some((percent, streaming.unwrap_or(state.selective)));
        if let Some(wake) = &state.wake {
            let _ = wake.try_send(());
        }
    }

    pub fn watch(&self) -> Watch {
        let (wake, events) = mpsc::sync_channel(1);
        self.0.lock().unwrap().wake = Some(wake.clone());
        let master = self.clone();
        let worker = thread::spawn(move || {
            let mut subscription: Option<Subscription> = None;
            let mut retry = Instant::now();
            let inputs_changed = Arc::new(AtomicBool::new(true));
            loop {
                if master.0.lock().unwrap().wake.is_none() {
                    break;
                }
                if subscription
                    .as_ref()
                    .is_some_and(|s| s.closed.load(Ordering::Acquire))
                {
                    subscription = None;
                }
                // A disconnected sound server can immediately close subscribe.
                // Back off even if the reader wakes us on each EOF.
                if subscription.is_none() && Instant::now() >= retry {
                    subscription = subscribe(wake.clone(), inputs_changed.clone());
                    inputs_changed.store(true, Ordering::Release);
                    retry = Instant::now() + Duration::from_secs(1);
                }
                let ok = master
                    .refresh(inputs_changed.swap(false, Ordering::AcqRel))
                    .is_ok();
                let seconds = if ok && subscription.is_some() { 10 } else { 1 };
                if events.recv_timeout(Duration::from_secs(seconds)).is_err() {
                    inputs_changed.store(true, Ordering::Release);
                }
            }
        });
        Watch {
            state: self.0.clone(),
            worker: Some(worker),
        }
    }

    fn refresh(&self, inputs_changed: bool) -> Result<()> {
        // No read or edit may target a sink halfway through a route change.
        let mut route = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        let (name, selective) = match route.as_mut() {
            Some(super::Output {
                name,
                selection: Some(selection),
                ..
            }) => {
                if inputs_changed {
                    // A player can close its audio stream between tracks.
                    selection.follow(name)?;
                }
                (name.clone(), true)
            }
            _ => (pulse(&["get-default-sink"])?, false),
        };
        let request = self.0.lock().unwrap().pending.take();
        let mut volume = Volume::read(&name)?;
        // A queued edit of the streamed app must never reach the PC speakers
        // after disconnect, even if the sound server was busy at the time.
        if let Some((percent, _)) = request.filter(|(_, app)| *app == selective) {
            volume.adjust(&name, percent)?;
            volume = Volume::read(&name)?;
        }
        let mut state = self.0.lock().unwrap();
        if state.pending.is_none() {
            state.publish(volume.percent());
            state.selective = selective;
        }
        Ok(())
    }
}

pub struct Watch {
    state: Arc<Mutex<State>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(wake) = self.state.lock().unwrap().wake.take() {
            let _ = wake.try_send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Subscription {
    child: Child,
    closed: Arc<AtomicBool>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn subscribe(wake: mpsc::SyncSender<()>, inputs_changed: Arc<AtomicBool>) -> Option<Subscription> {
    let mut child = command("pactl")
        .arg("subscribe")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let closed = Arc::new(AtomicBool::new(false));
    let eof = closed.clone();
    thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::result::Result::ok)
        {
            // Ignore clients (including our own reads) and volume edits of
            // individual streams. Only app capture follows new sink inputs.
            let opened = line.contains("'new' on sink-input #")
                && super::application::SELECTED.lock().unwrap().is_some();
            if opened {
                inputs_changed.store(true, Ordering::Release);
            }
            if opened || line.contains(" on sink #") || line.contains(" on server #") {
                let _ = wake.try_send(());
            }
        }
        eof.store(true, Ordering::Release);
        let _ = wake.try_send(());
    });
    Some(Subscription { child, closed })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_volume_follows_channel_map_and_keeps_balance() {
        let sinks = serde_json::json!([
            {"name": "other"},
            {
                "name": "pc", "mute": false, "channel_map": "front-right,front-left",
                "volume": {"front-left": {"value": 81920}, "front-right": {"value": 20480}}
            },
            {
                "name": "temporary", "mute": true, "channel_map": "mono",
                "volume": {"mono": {"value": 32768}}
            }
        ]);
        let mut volume = Volume::from_sinks(&sinks, "pc").unwrap();
        assert_eq!(volume.channels, [20480, 81920]);
        assert_eq!(volume.percent(), 125);
        assert_eq!(volume.scaled(NORMAL), [16384, 65536]);
        volume.muted = true;
        assert_eq!(volume.percent(), 0);
        assert_eq!(volume.stereo(), [20480, 81920]);
        let temporary = Volume::from_sinks(&sinks, "temporary").unwrap();
        assert_eq!(temporary.channels, [32768]);
        assert!(temporary.muted);
        assert!(Volume::from_sinks(&sinks, "other").is_err());
        assert!(Volume::from_sinks(&sinks, "removed").is_err());
    }

    #[test]
    fn map_surround_and_silent_mono_to_the_stereo_monitor() {
        let mut original = Volume {
            channels: vec![0],
            muted: false,
        };
        assert_eq!(original.stereo(), [0, 0]);
        assert_eq!(original.scaled(NORMAL), [NORMAL]);
        original.channels = vec![32768, 32768, 0, 16384, 16384, 32768];
        assert_eq!(original.stereo(), [32768, 32768]);
        assert_eq!(original.scaled(16384), [16384, 16384, 0, 8192, 8192, 16384]);
    }
}
