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
    glib::user_state_dir().join(crate::protocol::APP_ID)
}

#[derive(Default)]
pub struct Log {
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
    tcp: Option<crate::network::Report>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rtp: Option<crate::network::RtpReport>,
    stages: crate::network::StageReport,
    report: Report,
}

pub fn handle(state: &State, ws: &Socket, body: &str) {
    let mut session = state.borrow_mut();
    let Some(a) = session
        .active
        .iter_mut()
        .find(|a| &a.ws == ws && a.sender.is_some())
    else {
        return;
    };
    match body {
        "on" => {
            if a.sharing.is_none() {
                a.sharing = Some(Instant::now());
                a.network.sharing(true);
                a.stages.sharing(true);
                if let Some(rtp) = &a.rtp {
                    rtp.sharing(true);
                }
            }
            return;
        }
        "off" => {
            a.sharing = None;
            a.network.sharing(false);
            a.stages.sharing(false);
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

    if a.report_busy
        || a.last_report
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1))
    {
        return;
    }
    let Some(report) = Report::parse(body, &codec) else {
        return;
    };
    a.last_report = Some(Instant::now());
    a.report_busy = true;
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
        stages: a.stages.take(),
        report,
    };
    // Allow one outstanding write per listener, away from audio dispatch.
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
        if let Err(e) = &result {
            eprintln!("Could not save playback diagnostics: {e}");
        } else {
            session.log.saved = true;
            session.changed();
        }
        let current = session
            .active
            .iter_mut()
            .find(|a| a.ws == socket)
            .is_some_and(|a| {
                a.report_busy = false;
                a.sharing == Some(since) && a.sender.is_some()
            });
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
