//! Keep only the temporary stereo output at unity for the lifetime of a route.
//! No volume command ever targets the current default or a physical device.
use super::{application::Selection, command, pulse, Result};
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

#[derive(Debug, PartialEq)]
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

    pub(super) fn full(&self) -> bool {
        self.channels == [NORMAL, NORMAL] && !self.muted
    }

    pub(super) fn pin(name: &str) -> Result<()> {
        let current = Self::read(name)?;
        if current.full() {
            return Ok(());
        }
        // Specify both channels explicitly to reset any saved balance.
        // Only write changed values, since pactl reports our own edits too.
        if current.channels != [NORMAL, NORMAL] {
            pulse(&["set-sink-volume", name, "100%", "100%"])?;
        }
        if current.muted {
            pulse(&["set-sink-mute", name, "0"])?;
        }
        Ok(())
    }
}

// A single subscription covers volume keys and reopened app streams. The
// route stops and joins this worker before moving any streams back to the PC.
pub(super) struct Watch {
    stop: Arc<AtomicBool>,
    wake: mpsc::SyncSender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Watch {
    pub(super) fn start(name: String, selection: Option<Arc<Mutex<Selection>>>) -> Result<Self> {
        let (wake, events) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let notify = wake.clone();
        let worker = thread::Builder::new()
            .name("audio-output".into())
            .spawn(move || {
                let mut subscription: Option<Subscription> = None;
                let mut retry = Instant::now();
                let inputs_changed = Arc::new(AtomicBool::new(true));
                while !stopped.load(Ordering::Acquire) {
                    if subscription
                        .as_ref()
                        .is_some_and(|s| s.closed.load(Ordering::Acquire))
                    {
                        subscription = None;
                    }
                    // If pactl immediately exits, wait before resubscribing.
                    let starting = subscription.is_none() && Instant::now() >= retry;
                    if starting {
                        subscription = subscribe(
                            notify.clone(),
                            selection.as_ref().map(|_| inputs_changed.clone()),
                        );
                        inputs_changed.store(true, Ordering::Release);
                        retry = Instant::now() + Duration::from_secs(1);
                    }
                    let mut ok = Volume::pin(&name).is_ok();
                    if let Some(selection) = &selection {
                        if inputs_changed.swap(false, Ordering::AcqRel) {
                            // An app can close and reopen its stream between tracks.
                            ok &= selection.lock().unwrap().follow(&name).is_ok();
                        }
                    }
                    // Check again once the subscription has had time to open,
                    // and poll while disconnected so missed events are repaired.
                    let wait = if starting || !ok || subscription.is_none() {
                        Duration::from_millis(250)
                    } else {
                        Duration::from_secs(10)
                    };
                    if events.recv_timeout(wait).is_err() {
                        inputs_changed.store(true, Ordering::Release);
                    }
                }
            })
            .map_err(|e| format!("Could not monitor the audio output: {e}"))?;
        Ok(Self {
            stop,
            wake,
            worker: Some(worker),
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(());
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

fn subscribe(
    wake: mpsc::SyncSender<()>,
    inputs_changed: Option<Arc<AtomicBool>>,
) -> Option<Subscription> {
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
            // Ignore clients (including our own reads) and per-app volume.
            if line.contains("'new' on sink-input #") {
                let Some(changed) = &inputs_changed else {
                    continue;
                };
                changed.store(true, Ordering::Release);
            } else if !line.contains(" on sink #") {
                continue;
            }
            let _ = wake.try_send(());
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
    fn unity_requires_both_channels_at_exactly_full_and_unmuted() {
        let sinks = serde_json::json!([
            {"name": "pc"},
            {
                "name": "temporary", "mute": false, "channel_map": "front-right,front-left",
                "volume": {"front-left": {"value": 65536}, "front-right": {"value": 65535}}
            }
        ]);
        let mut level = Volume::from_sinks(&sinks, "temporary").unwrap();
        assert_eq!(level.channels, [65535, NORMAL]);
        assert!(!level.full());
        level.channels[0] = NORMAL + 1;
        assert!(!level.full());
        level.channels[0] = NORMAL;
        assert!(level.full());
        level.muted = true;
        assert!(!level.full());
        assert!(Volume::from_sinks(&sinks, "removed").is_err());
    }
}
