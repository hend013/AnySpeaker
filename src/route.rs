use crate::Result;
use std::{
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[path = "route/application.rs"]
pub(crate) mod application;
#[path = "route/volume.rs"]
mod volume;

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C");
    // WirePlumber distinguishes Flatpak audio managers from ordinary players.
    // Only pactl manages the route. Leave the recorder's permissions unchanged.
    if std::env::var_os("FLATPAK_ID").is_some() {
        command.env("PULSE_PROP", "media.category=Manager");
    }
    command
}

fn pulse(args: &[&str]) -> Result<String> {
    let out = command("timeout")
        .args(["--kill-after=0.25s", "1.5s", "pactl"])
        .args(args)
        .output()
        .map_err(|e| format!("Could not run timeout for pactl: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let reason = if matches!(out.status.code(), Some(124 | 137) | None) {
        "timed out".to_owned()
    } else {
        String::from_utf8_lossy(&out.stderr).trim().to_string()
    };
    Err(format!("pactl {}: {reason}", args.join(" ")))
}

fn move_audio(from: &str, to: &str, warnings: &mut Vec<String>) -> Result<()> {
    let sinks = pulse(&["list", "short", "sinks"])?;
    let id = sinks
        .lines()
        .find_map(|row| {
            let mut f = row.split_whitespace();
            let id = f.next()?;
            (f.next()? == from).then_some(id)
        })
        .ok_or_else(|| format!("Audio output {from} is unavailable"))?;
    let start = Instant::now();
    for row in pulse(&["list", "short", "sink-inputs"])?.lines() {
        let mut f = row.split_whitespace();
        if let (Some(stream), Some(target)) = (f.next(), f.next()) {
            if target == id {
                if start.elapsed() > Duration::from_secs(2) {
                    return Err(format!("Timed out moving audio to {to}"));
                }
                // A stream can disappear between listing and moving it.
                if let Err(e) = pulse(&["move-sink-input", stream, to]) {
                    warnings.push(e);
                }
            }
        }
    }
    Ok(())
}

// One temporary output for the process. Capture workers take this lock only
// when joining or leaving. Hold it across setup and final restoration so a
// new listener never saves a half-restored temporary sink as its default.
static OUTPUT: Mutex<Option<Output>> = Mutex::new(None);

struct Output {
    previous: String,
    name: String,
    module: String,
    listeners: usize,
    watch: Option<volume::Watch>,
    selection: Option<Arc<Mutex<application::Selection>>>,
}

pub struct Route<'a> {
    name: String,
    warnings: &'a mut Vec<String>,
}

impl<'a> Route<'a> {
    pub fn new(warnings: &'a mut Vec<String>) -> Result<Self> {
        let mut shared = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        let output = match shared.as_mut() {
            Some(output) => output,
            None => shared.insert(Output::create(warnings)?),
        };
        output.listeners += 1;
        Ok(Self {
            name: output.name.clone(),
            warnings,
        })
    }

    pub fn monitor(&self) -> String {
        format!("{}.monitor", self.sink())
    }

    pub fn sink(&self) -> &str {
        &self.name
    }
}

impl Drop for Route<'_> {
    fn drop(&mut self) {
        let mut shared = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(output) = shared.as_mut() {
            output.listeners -= 1;
            if output.listeners == 0 {
                output.restore(self.warnings);
                *shared = None;
            }
        }
    }
}

impl Output {
    fn create(warnings: &mut Vec<String>) -> Result<Self> {
        let selection = application::SELECTED.lock().unwrap().clone();
        let previous = pulse(&["get-default-sink"])?;
        let name = format!("{}_{}", crate::APP_ID, std::process::id());
        let sink_name = format!("sink_name={name}");
        let description = format!("sink_properties=device.description={}", crate::TITLE);
        // A 24-bit listener may join after a compressed stream has started.
        // Keep the monitor at floating-point precision for its whole lifetime.
        let module = pulse(&[
            "load-module",
            "module-null-sink",
            &sink_name,
            &description,
            "rate=48000",
            "channels=2",
            "format=float32le",
        ])?;
        let mut output = Self {
            previous,
            name,
            module,
            listeners: 0,
            watch: None,
            selection: selection.map(|app| Arc::new(Mutex::new(application::Selection::new(app)))),
        };
        if let Err(error) = output.activate(warnings) {
            output.restore(warnings);
            return Err(error);
        }
        Ok(output)
    }

    fn activate(&mut self, warnings: &mut Vec<String>) -> Result<()> {
        // Sound servers may remember a previous sink volume. Set both
        // channels to unity before routing the first sample.
        volume::Volume::pin(&self.name)?;
        if let Some(selection) = &self.selection {
            // Don't start an application stream if a sound server policy
            // made the temporary output the default for all applications.
            if pulse(&["get-default-sink"])? == self.name {
                return Err("The audio server switched all apps to AnySpeaker.".into());
            }
            if !selection.lock().unwrap().follow(&self.name)? {
                return Err("Play audio in the selected application or choose another audio source in Settings.".into());
            }
        } else {
            pulse(&["set-default-sink", &self.name])?;
            move_audio(&self.previous, &self.name, warnings)?;
        }
        self.watch = Some(volume::Watch::start(
            self.name.clone(),
            self.selection.clone(),
        )?);
        Ok(())
    }

    fn restore_default(&self, mut run: impl FnMut(&[&str]) -> Result<String>) -> Result<String> {
        let current = run(&["get-default-sink"])?;
        // Streams still on the temporary sink must follow the user's new output too.
        if current != self.name {
            return Ok(current);
        }
        run(&["set-default-sink", &self.previous])?;
        Ok(self.previous.clone())
    }

    fn restore(&mut self, warnings: &mut Vec<String>) {
        // Leave the original output's level, balance and mute untouched.
        drop(self.watch.take());
        // Still try to move streams and unload the sink after a command failure.
        let target = self.restore_default(pulse).unwrap_or_else(|e| {
            warnings.push(e);
            self.previous.clone()
        });
        let moved = match &self.selection {
            Some(selection) => {
                selection
                    .lock()
                    .unwrap()
                    .restore(&self.name, &self.previous, &target, warnings)
            }
            None => move_audio(&self.name, &target, warnings),
        };
        if let Err(e) = moved {
            warnings.push(e);
        }
        if let Err(e) = pulse(&["unload-module", &self.module]) {
            warnings.push(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "run with bash tests/desktop.sh on its private PipeWire server"]
    fn application_stream() {
        use std::{fs::File, process::Child, thread};
        let runtime = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
        assert_eq!(
            std::env::var("PULSE_SERVER").unwrap(),
            format!("unix:{runtime}/pulse/native")
        );
        const PC: &str = "isolated_test_output";
        let default = || pulse(&["get-default-sink"]).unwrap();
        assert_eq!(default(), PC);
        let original = volume::Volume::read(PC).unwrap();

        struct Player(Child);
        impl Drop for Player {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        fn play(id: &str) -> Player {
            Player(
                Command::new("pacat")
                    .args([
                        "--playback",
                        "--raw",
                        "--client-name=Music",
                        &format!("--property=application.id={id}"),
                    ])
                    .stdin(File::open("/dev/zero").unwrap())
                    .spawn()
                    .unwrap(),
            )
        }
        fn until(mut ready: impl FnMut() -> bool) {
            let start = Instant::now();
            while !ready() {
                assert!(
                    start.elapsed() < Duration::from_secs(4),
                    "Timed out waiting for the test audio graph"
                );
                thread::sleep(Duration::from_millis(20));
            }
        }
        let find = |id: &str| {
            application::inputs()
                .unwrap()
                .into_iter()
                .find(|i| i.app.id == id)
        };
        let target = play("org.test.Target");
        let _other = play("org.test.Other");
        until(|| find("org.test.Target").is_some() && find("org.test.Other").is_some());
        let input = find("org.test.Target").unwrap();
        let pc = input.sink;
        *application::SELECTED.lock().unwrap() = Some(input.app);
        let mut warnings = Vec::new();
        let route = Route::new(&mut warnings).unwrap();
        let sink = route.sink().to_owned();
        // PipeWire may publish the new link after pactl returns. Wait for
        // the target to reach this specific sink before testing its level.
        let selected = pulse(&["list", "short", "sinks"])
            .unwrap()
            .lines()
            .find_map(|row| {
                let mut fields = row.split_whitespace();
                let id = fields.next()?.parse::<u32>().ok()?;
                (fields.next()? == sink).then_some(id)
            })
            .unwrap();
        assert_ne!(pc, selected);
        until(|| find("org.test.Target").is_some_and(|i| i.sink == selected));
        assert_eq!(default(), PC);
        assert_eq!(find("org.test.Other").unwrap().sink, pc);

        pulse(&["set-sink-volume", &sink, "45%"]).unwrap();
        pulse(&["set-sink-mute", &sink, "1"]).unwrap();
        until(|| volume::Volume::read(&sink).unwrap().full());
        assert_eq!(volume::Volume::read(PC).unwrap(), original);

        drop(target);
        until(|| find("org.test.Target").is_none());
        let reopened = play("org.test.Target");
        until(|| find("org.test.Target").is_some_and(|i| i.sink == selected));
        let mut second_warnings = Vec::new();
        let second = Route::new(&mut second_warnings).unwrap();
        assert_eq!(second.sink(), sink);
        drop(second);
        assert_eq!(find("org.test.Target").unwrap().sink, selected);
        drop(route);
        assert!(
            warnings.is_empty() && second_warnings.is_empty(),
            "{warnings:?}, {second_warnings:?}"
        );
        assert_eq!(default(), PC);
        assert_eq!(find("org.test.Target").unwrap().sink, pc);
        assert_eq!(find("org.test.Other").unwrap().sink, pc);
        assert_eq!(volume::Volume::read(PC).unwrap(), original);
        assert!(!pulse(&["list", "short", "sinks"]).unwrap().contains(&sink));

        // Never silently fall back to streaming all applications.
        drop(reopened);
        until(|| find("org.test.Target").is_none());
        assert!(Route::new(&mut warnings).is_err());
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(default(), PC);
        assert_eq!(find("org.test.Other").unwrap().sink, pc);
        assert!(!pulse(&["list", "short", "sinks"]).unwrap().contains(&sink));
        *application::SELECTED.lock().unwrap() = None;
    }

    #[test]
    fn remaining_streams_follow_the_selected_default_on_stop() {
        let output = Output {
            previous: "speakers".into(),
            name: "temporary".into(),
            module: "123".into(),
            listeners: 0,
            watch: None,
            selection: None,
        };
        let target = output.restore_default(|args| {
            assert_eq!(args, ["get-default-sink"]);
            Ok("headphones".into())
        });
        assert_eq!(target.unwrap(), "headphones");

        let mut restored = false;
        let target = output.restore_default(|args| match args {
            ["get-default-sink"] => Ok("temporary".into()),
            ["set-default-sink", "speakers"] => {
                restored = true;
                Ok(String::new())
            }
            _ => panic!("unexpected command {args:?}"),
        });
        assert_eq!(target.unwrap(), "speakers");
        assert!(restored);
    }
}
