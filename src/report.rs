//! Accept measurements only. Never persist raw messages from a browser.
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    path::Path,
};

pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub const FILE: &str = "diagnostics.jsonl";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Underrun {
    capture_ms: u32,
    arrival_ms: u32,
    dispatch_ms: u32,
    timer_ms: u32,
    prior_queue_ms: u32,
    prior_scheduled_ms: u32,
    timer_ticks: u32,
    page_hidden: bool,
    slow_timers: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Protocol {
    Udp,
    Tcp,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Metrics {
    Adaptive {
        preset_ms: u16,
        target_ms: u16,
        queued_ms: u16,
        flight_ms: u16,
        sample_rate: u32,
        speed_ppm: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        capture_age_ms: Option<u32>,
        capture_max_ms: u32,
        arrival_max_ms: u32,
        dispatch_max_ms: u32,
        timer_max_ms: u32,
        late_timer_ticks: u32,
        page_hidden: bool,
        underruns: u32,
        empty_ms: u32,
        resets: u32,
        interruptions: u32,
        discarded_ms: u32,
        skipped_ms: u32,
        latest_underrun: Option<Underrun>,
    },
    Webrtc {
        received: u32,
        lost: Option<i32>,
        concealed: Option<u32>,
        jitter_ms: Option<u32>,
        buffer_ms: Option<u32>,
        minimum_buffer_ms: Option<u32>,
        discarded_packets: Option<u32>,
        silent_concealed: Option<u32>,
        timer_late_ms: Option<u32>,
        page_hidden: Option<bool>,
        target_buffer_ms: Option<u32>,
        requested_buffer_ms: Option<u16>,
        concealment_events: Option<u32>,
        media_rtt_ms: Option<u32>,
        protocol: Option<Protocol>,
        loss_ppm: Option<u32>,
        kbps: Option<u32>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    interval_ms: u32,
    rtt_ms: Option<u32>,
    metrics: Metrics,
}

impl Report {
    pub fn parse(body: &str, codec: &str) -> Option<Self> {
        if body.len() > 2048 {
            return None;
        }
        let report: Self = serde_json::from_str(body).ok()?;
        let valid = match report.metrics {
            Metrics::Adaptive {
                preset_ms,
                target_ms,
                flight_ms,
                ..
            } => {
                crate::protocol::adaptive(codec)
                    && match preset_ms {
                        250 => codec == "pcm" && target_ms == 250 && flight_ms <= 2250,
                        48 => (48..=96).contains(&target_ms) && flight_ms <= 260,
                        65 | 125 | 190 => {
                            (preset_ms..=2000).contains(&target_ms) && flight_ms <= 2250
                        }
                        _ => false,
                    }
            }
            Metrics::Webrtc {
                loss_ppm,
                requested_buffer_ms,
                ..
            } => {
                crate::protocol::opus_bitrate(codec).is_some()
                    && loss_ppm.is_none_or(|loss| loss <= 1_000_000)
                    && matches!(
                        requested_buffer_ms,
                        None | Some(10 | 20 | 30 | 40 | 60 | 80)
                    )
            }
        };
        (valid && report.interval_ms > 0).then_some(report)
    }
}

pub fn append(dir: &Path, line: &[u8]) -> io::Result<()> {
    // Different listeners can submit at the same time. Rotate and append
    // as one operation, on the background writers only.
    static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder.recursive(true).create(dir)?;
    let path = dir.join(FILE);
    if let Ok(meta) = fs::symlink_metadata(&path) {
        let private = meta.permissions().mode() & 0o077 == 0;
        if !meta.is_file() || !private {
            return Err(io::Error::other("Expected a private diagnostics file"));
        }
        if meta.len() + line.len() as u64 > MAX_BYTES {
            fs::rename(&path, dir.join("diagnostics.previous.jsonl"))?;
        }
    }
    let mut options = OpenOptions::new();
    options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    options
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_valid_metrics_for_the_current_transport() {
        let body = r#"{"interval_ms":2000,"rtt_ms":5,"metrics":{"kind":"webrtc","received":87,"lost":-1,"jitter_ms":6}}"#;
        for mode in ["rtc", "rtc256", "rtc320"] {
            assert!(Report::parse(body, mode).is_some());
        }
        let full = body.replace("87", r#"87,"media_rtt_ms":7,"protocol":"udp","loss_ppm":0,"kbps":251,"concealment_events":1,"target_buffer_ms":24,"requested_buffer_ms":20"#);
        assert!(Report::parse(&full, "rtc256").is_some());
        let fast = full.replace(r#""requested_buffer_ms":20"#, r#""requested_buffer_ms":10,"minimum_buffer_ms":12,"silent_concealed":21,"discarded_packets":1,"timer_late_ms":0,"page_hidden":false"#);
        assert!(Report::parse(&fast, "rtc256").is_some());
        assert!(Report::parse(&fast.replace("ms\":10,", "ms\":11,"), "rtc256").is_none());
        assert!(Report::parse(&full.replace("udp", "example"), "rtc256").is_none());
        assert!(Report::parse(&full.replace("ppm\":0", "ppm\":1000001"), "rtc256").is_none());
        for mode in ["ima", "pcm", "pcm24", "flac", "rtc999"] {
            assert!(Report::parse(body, mode).is_none());
        }
        for bad in [
            body.replace("87", "-42"),
            body.replace("87", r#"87,"url":"example""#),
            body.replace("2000", r#"2000,"name":"example""#),
            body.replace("2000", "0"),
            body.to_string() + &" ".repeat(2048),
        ] {
            assert!(Report::parse(&bad, "rtc").is_none());
        }
    }
}
