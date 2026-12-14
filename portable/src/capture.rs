use crate::{audio::Pipeline, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Options {
    pub direct: bool,
}

impl Options {
    pub fn name(self) -> &'static str {
        if self.direct {
            "PipeWire"
        } else {
            "PulseAudio"
        }
    }
}

pub fn run(mut pipeline: Pipeline, stop: &AtomicBool, options: Options) -> Result<()> {
    use std::{
        io::Read,
        process::{Command, Stdio},
        time::Duration,
    };
    let mut warnings = Vec::new();
    let route = crate::route::Route::new(&mut warnings, true)?;
    let mut recorder = if options.direct {
        let mut command = Command::new("pw-record");
        command.args([
            "--raw",
            "--format=f32",
            "--rate=48000",
            "--channels=2",
            "--latency=10ms",
            "--target",
            route.sink(),
            "--properties",
            "{ stream.capture.sink = true node.dont-reconnect = true }",
            "-",
        ]);
        command
    } else {
        let mut command = Command::new("parec");
        command.args([
            "--raw",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=10",
            "--device",
            &route.monitor(),
        ]);
        command
    };
    let mut child = recorder
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start {} capture: {e}", options.name()))?;
    let mut audio = child.stdout.take().unwrap();
    let result = std::thread::scope(|scope| {
        let worker = scope.spawn(move || -> Result<()> {
            let mut bytes = [0u8; 480 * 8];
            loop {
                audio.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                let samples: [f32; 960] = std::array::from_fn(|i| {
                    f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
                });
                pipeline.push(&samples, 2, 48000, Instant::now())?;
            }
        });
        while !stop.load(Ordering::Acquire) && !worker.is_finished() {
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = child.kill();
        let _ = child.wait();
        let result = worker.join().map_err(|_| "Audio worker failed")?;
        if stop.load(Ordering::Acquire) {
            Ok(())
        } else {
            result
        }
    });
    drop(route);
    if warnings.is_empty() {
        result
    } else {
        Err(warnings.join(" "))
    }
}
