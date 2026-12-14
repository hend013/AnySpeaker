use crate::{audio::Pipeline, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[cfg(any(windows, target_os = "macos"))]
pub fn run(mut pipeline: Pipeline, stop: &AtomicBool) -> Result<()> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::mpsc::{sync_channel, RecvTimeoutError};
    use std::time::Duration;

    // Only ever open the render endpoint. On Core Audio, CPAL uses the
    // device input instead of a process tap for a duplex device. Reject it
    // explicitly so choosing a headset cannot turn on a microphone.
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("No default audio output")?;
    #[cfg(target_os = "macos")]
    if device.supports_input() {
        return Err(
            "Choose an output-only device such as Mac speakers, then press Play again.".into(),
        );
    }
    let config = device
        .default_output_config()
        .map_err(|e| e.to_string())?
        .config();
    let channels = config.channels as usize;
    let rate = config.sample_rate;
    if !(1..=2).contains(&channels) || !(8000..=192000).contains(&rate) {
        return Err("Select a mono or stereo audio output and try again.".into());
    }
    let (tx, rx) = sync_channel(12);
    let (errors, failed) = sync_channel(1);
    let stream = device
        .build_input_stream(
            config,
            move |samples: &[f32], _| {
                let _ = tx.try_send((Instant::now(), samples.to_vec()));
            },
            move |e| {
                let _ = errors.try_send(e);
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    while !stop.load(Ordering::Acquire) {
        if let Ok(error) = failed.try_recv() {
            return Err(error.to_string());
        }
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok((when, samples)) => pipeline.push(&samples, channels, rate, when)?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("Audio device disconnected".into()),
        }
    }
    // Dropping the stream releases WASAPI or the private Core Audio tap.
    // Neither path changes the user's default output or volume.
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn run(mut pipeline: Pipeline, stop: &AtomicBool) -> Result<()> {
    use std::{
        io::Read,
        process::{Command, Stdio},
        time::Duration,
    };
    let mut warnings = Vec::new();
    // PipeWire can deny set-default-sink to sandboxed clients. Read only the
    // output monitor there, leaving the host's default and streams untouched.
    let route = if crate::is_flatpak() {
        None
    } else {
        Some(crate::route::Route::new(&mut warnings, true)?)
    };
    let monitor = route.as_ref().map(crate::route::Route::monitor);
    let mut child = Command::new("parec")
        .args([
            "--raw",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=10",
            "--device",
            monitor.as_deref().unwrap_or("@DEFAULT_MONITOR@"),
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start parec: {e}"))?;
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
