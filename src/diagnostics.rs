// The browser may only submit playback measurements for its own live stream.
// Parse and re-serialize a closed schema so the log never contains raw messages.
use super::{Socket, State, WebsocketState};
use crate::report::{append, Report};
#[cfg(test)]
use crate::report::{FILE, MAX_BYTES};
use serde::Serialize;
#[cfg(test)]
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::PermissionsExt,
};
use std::{
    io,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub fn directory() -> PathBuf {
    glib::user_state_dir().join(super::APP_ID)
}

#[derive(Default)]
pub struct Log {
    last: Option<Instant>,
    busy: bool,
    pub saved: bool,
}

#[derive(Serialize)]
struct Record {
    timestamp_ms: u128,
    sharing_ms: u128,
    version: &'static str,
    codec: String,
    speaker_eq: bool,
    direct_pipewire: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    tcp: Option<super::network::Report>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rtp: Option<super::network::RtpReport>,
    report: Report,
}

pub fn handle(state: &State, ws: &Socket, body: &str) {
    let mut session = state.borrow_mut();
    let super::Session { log, active, .. } = &mut *session;
    let Some(a) = active
        .as_mut()
        .filter(|a| &a.ws == ws && a.sender.is_some())
    else {
        return;
    };
    match body {
        "on" => {
            if a.sharing.is_none() {
                a.sharing = Some(Instant::now());
                a.network.sharing(true);
                if let Some(rtp) = &a.rtp {
                    rtp.sharing(true);
                }
            }
            return;
        }
        "off" => {
            a.sharing = None;
            a.network.sharing(false);
            if let Some(rtp) = &a.rtp {
                rtp.sharing(false);
            }
            return;
        }
        _ => {}
    }
    let Some(since) = a.sharing else { return };
    let codec = a.codec.clone();
    let direct_pipewire = a.native;
    let speaker_eq = a.speaker_eq;

    if log.busy
        || log
            .last
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1))
    {
        return;
    }
    let Some(report) = Report::parse(body, &codec) else {
        return;
    };
    log.last = Some(Instant::now());
    log.busy = true;
    let record = Record {
        timestamp_ms: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        sharing_ms: since.elapsed().as_millis(),
        version: env!("CARGO_PKG_VERSION"),
        codec,
        speaker_eq,
        direct_pipewire,
        tcp: a.network.take_report(),
        rtp: a.rtp.as_ref().and_then(|m| m.take_report()),
        report,
    };
    // Only one write may be outstanding. A slow disk must never hold up audio.
    let job = gio::spawn_blocking(move || {
        let mut line = serde_json::to_vec(&record)?;
        line.push(b'\n');
        append(&directory(), &line)
    });
    let weak = Rc::downgrade(state);
    let socket = ws.clone();
    glib::spawn_future_local(async move {
        let result = job
            .await
            .unwrap_or_else(|_| Err(io::Error::other("Diagnostics worker stopped")));
        let Some(state) = weak.upgrade() else { return };
        let mut session = state.borrow_mut();
        session.log.busy = false;
        if let Err(e) = &result {
            eprintln!("Could not save playback diagnostics: {e}");
        } else {
            session.log.saved = true;
        }
        let current = session
            .active
            .as_ref()
            .is_some_and(|a| a.ws == socket && a.sharing == Some(since) && a.sender.is_some());
        drop(session);
        if current && socket.state() == WebsocketState::Open {
            socket.send_text(if result.is_ok() {
                "diag:saved"
            } else {
                "diag:failed"
            });
        }
    });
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

    #[test]
    fn private_log_rotation() {
        let dir = std::env::temp_dir().join(format!("anyspeaker-{}", glib::uuid_string_random()));
        append(&dir, b"{}\n").unwrap();
        let path = dir.join(FILE);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_BYTES)
            .unwrap();
        append(&dir, b"{}\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{}\n");
        assert_eq!(
            fs::metadata(dir.join("diagnostics.previous.jsonl"))
                .unwrap()
                .len(),
            MAX_BYTES
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
