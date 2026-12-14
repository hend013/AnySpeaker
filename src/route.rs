use crate::Result;
use std::{
    process::Command,
    time::{Duration, Instant},
};

fn pulse(args: &[&str]) -> Result<String> {
    let mut command = Command::new("timeout");
    // WirePlumber distinguishes Flatpak audio managers from ordinary players.
    // Only pactl manages the route. Leave the recorder's permissions unchanged.
    if std::env::var_os("FLATPAK_ID").is_some() {
        command.env("PULSE_PROP", "media.category=Manager");
    }
    let out = command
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

pub struct Route<'a> {
    previous: String,
    name: String,
    module: String,
    warnings: &'a mut Vec<String>,
}
impl<'a> Route<'a> {
    pub fn new(warnings: &'a mut Vec<String>, high_precision: bool) -> Result<Self> {
        let previous = pulse(&["get-default-sink"])?;
        let name = format!("{}_{}", crate::APP_ID, std::process::id());
        let sink_name = format!("sink_name={name}");
        let description = format!("sink_properties=device.description={}", crate::TITLE);
        let mut args = vec![
            "load-module",
            "module-null-sink",
            &sink_name,
            &description,
            "rate=48000",
            "channels=2",
        ];
        if high_precision {
            args.push("format=float32le");
        }
        let module = pulse(&args)?;
        let route = Self {
            previous,
            name,
            module,
            warnings,
        };
        pulse(&["set-sink-mute", &route.name, "0"])?;
        pulse(&["set-sink-volume", &route.name, "100%"])?;
        pulse(&["set-default-sink", &route.name])?;
        move_audio(&route.previous, &route.name, route.warnings)?;
        Ok(route)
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
        // Respect an output selected by the user during playback. Always try
        // the remaining cleanup steps even if a device or a stream vanished.
        let restore = pulse(&["get-default-sink"]).and_then(|current| {
            if current == self.name {
                pulse(&["set-default-sink", &self.previous])?;
            }
            Ok(())
        });
        if let Err(e) = restore {
            self.warnings.push(e);
        }
        if let Err(e) = move_audio(&self.name, &self.previous, self.warnings) {
            self.warnings.push(e);
        }
        if let Err(e) = pulse(&["unload-module", &self.module]) {
            self.warnings.push(e);
        }
    }
}
