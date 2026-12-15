//! Offline package smoke test. No display, audio server or listening socket needed.
use crate::{media::engine, Result};
use gio::prelude::*;
use std::process::Command;

pub fn check() -> Result<()> {
    crate::ui::pairing_code("http://192.168.1.1:8090/check/")?;
    crate::brand::png(180)?;
    if std::env::var_os("GDK_PIXBUF_MODULE_FILE").is_some() {
        let svg = glib::Bytes::from_static(include_bytes!("../assets/anyspeaker.svg"));
        gtk::gdk_pixbuf::Pixbuf::from_stream(
            &gio::MemoryInputStream::from_bytes(&svg),
            None::<&gio::Cancellable>,
        )
        .map_err(|e| format!("Cannot load GTK icons: {e}"))?;
    }
    for tool in ["pactl", "timeout", "tar", "gzip"] {
        let output = Command::new(tool)
            .arg("--version")
            .output()
            .map_err(|e| format!("{tool}: {e}"))?;
        if !output.status.success() {
            return Err(format!("Could not run {tool}"));
        }
    }
    if !gio::TlsBackend::default().supports_tls() {
        return Err("Missing TLS support for update checks".into());
    }
    gst::init().map_err(|e| e.to_string())?;
    // WebRTC runs in the executable. Only capture and codecs use plugins.
    for name in ["pulsesrc", "pipewiresrc", "appsrc"] {
        gst::ElementFactory::make(name)
            .build()
            .map_err(|e| format!("Missing GStreamer element {name}: {e}"))?;
    }
    // Exercise the same appsrc bridge, EQ and codec path as real playback.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())?;
    let engine = engine::Engine::default();
    for mode in [
        "music", "ima", "flac", "pcm", "pcm24", "rtc", "rtc256", "rtc320",
    ] {
        let format = engine::Format {
            mode: mode.into(),
            native: false,
            eq: true,
            video: false,
        };
        let mut feed = engine.subscribe(
            "audiotestsrc is-live=true samplesperbuffer=480",
            &format,
            100,
        )?;
        runtime.block_on(async {
            let (packet, _, _) =
                tokio::time::timeout(std::time::Duration::from_secs(2), feed.next())
                    .await
                    .map_err(|_| format!("No encoded audio for {mode}"))??;
            if packet.bytes().is_empty() {
                return Err(format!("Empty audio for {mode}"));
            }
            feed.spectrum(false)?;
            Ok(())
        })?;
    }
    println!("AnySpeaker {} runtime OK", env!("CARGO_PKG_VERSION"));
    Ok(())
}
