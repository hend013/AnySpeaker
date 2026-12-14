//! GTK session state and dispatch. Only the GTK thread owns the socket.
mod capture;
mod diagnostics;
mod indicator;
#[cfg(test)]
mod tests;

use crate::{flow, network, protocol, Result};
use capture::{Capture, Frame};
pub(super) use diagnostics::directory as diagnostics_directory;
use glib::ObjectType;
use soup::{WebsocketConnection as Socket, WebsocketState};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

struct Active {
    indicator: Option<indicator::Indicator>,
    levels: [u8; 40],
    new_levels: bool,
    network: network::Monitor,
    rtp: Option<Arc<network::RtpMonitor>>,
    codec: String,
    speaker_eq: bool,
    native: bool,
    sharing: Option<Instant>,
    frames: Option<glib::SourceId>,
    ws: Socket,
    sender: Option<mpsc::SyncSender<String>>,
    worker: thread::JoinHandle<(Result<()>, Vec<String>)>,
    flow: flow::Flow,
    last: Instant,
}

impl Active {
    // At most one current visualiser update per poll. A delayed main loop
    // can drain multiple frames without replaying stale graphics.
    fn visualiser(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.new_levels) {
            return None;
        }
        if self.flow.under_pressure() || self.network.busy() {
            self.network.skip_visualiser();
            return None;
        }
        let mut line = String::with_capacity(44);
        line.push_str("viz:");
        line.extend(
            self.levels
                .iter()
                .map(|v| char::from(33 + ((*v as u16 * 9 / 10) as u8))),
        );
        Some(line)
    }

    fn detach_frames(&mut self) {
        if let Some(id) = self.frames.take() {
            if let Some(src) = glib::MainContext::default().find_source_by_id(&id) {
                src.destroy();
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Session {
    log: diagnostics::Log,
    active: Option<Active>,
    quitting: bool,
    pub(super) stopped_by_pc: bool,
    pub(super) warning: Option<String>,
}

impl Session {
    pub(super) fn status(&self) -> &str {
        match self.active.as_ref() {
            Some(a) if a.sender.is_none() => "stopping",
            Some(a) => &a.codec,
            None if self.warning.is_some() => "warning",
            None => "idle",
        }
    }

    pub(super) fn tcp(&self) -> Option<(network::Snapshot, bool)> {
        let active = self.active.as_ref().filter(|a| a.sender.is_some())?;
        Some((active.network.latest?, active.network.priority))
    }

    pub(super) fn levels(&self) -> [u8; 40] {
        self.active.as_ref().map_or([0; 40], |a| a.levels)
    }

    pub(super) fn diagnostics_saved(&self) -> bool {
        self.log.saved
    }
}

pub(super) type State = Rc<RefCell<Session>>;

pub(super) enum StopReason<'a> {
    Desktop,
    Disconnect(&'a Socket),
    Timeout,
}

// Keep the slot reserved until the worker has restored the previous route.
// Closing a socket may synchronously call back into stop().
pub(super) fn stop(state: &State, reason: StopReason<'_>) {
    let (socket, stopped_by_pc) = {
        let mut session = state.borrow_mut();
        let Some(a) = session.active.as_mut() else {
            return;
        };
        if matches!(reason, StopReason::Disconnect(ws) if ws != &a.ws) || a.sender.take().is_none()
        {
            return;
        }
        // A disconnect can reach us between the panel click and the next poll.
        let clicked = a.indicator.take().is_some_and(|i| i.stop_requested());
        a.detach_frames();
        let socket = a.ws.clone();
        session.stopped_by_pc = clicked || matches!(reason, StopReason::Desktop);
        (socket, session.stopped_by_pc)
    };
    if socket.state() == WebsocketState::Open {
        if stopped_by_pc {
            notify_stopped(&socket);
        } else {
            socket.close(1000, None);
        }
    }
}

fn notify_stopped(ws: &Socket) {
    ws.send_text("stopped");
    ws.close(4001, Some("Stopped on PC"));
}

pub(super) fn request_quit(state: &State) {
    state.borrow_mut().quitting = true;
    stop(state, StopReason::Desktop);
}

pub(super) fn poll(state: &State) -> glib::ControlFlow {
    let mut session = state.borrow_mut();
    if let Some(a) = session.active.as_mut() {
        if a.indicator
            .as_ref()
            .is_some_and(indicator::Indicator::stop_requested)
        {
            drop(session);
            stop(state, StopReason::Desktop);
        } else if a.worker.is_finished() {
            let mut a = session.active.take().unwrap();
            drop(session);
            a.detach_frames();
            let (result, warnings) = a.worker.join().unwrap_or_else(|_| {
                (
                    Err("Audio worker failed".into()),
                    vec!["Check the desktop audio output.".into()],
                )
            });
            if !warnings.is_empty() {
                let warning = warnings.join("\n");
                eprintln!("Audio routing warning: {warning}");
                state.borrow_mut().warning = Some(warning);
            }
            if a.ws.state() == WebsocketState::Open {
                if let Err(e) = result {
                    a.ws.send_text(&format!("Error: {e}"));
                }
                a.ws.close(1000, None);
            }
        } else if a.last.elapsed() > Duration::from_secs(9) {
            drop(session);
            stop(state, StopReason::Timeout);
        } else if a.sender.is_some() && a.ws.state() == WebsocketState::Open {
            a.network.tick();
            if let Some(line) = a.visualiser() {
                let ws = a.ws.clone();
                drop(session);
                ws.send_text(&line);
            }
        }
    } else if session.quitting {
        gtk::main_quit();
        return glib::ControlFlow::Break;
    }
    glib::ControlFlow::Continue
}

pub(super) fn handle(
    state: &State,
    ws: &Socket,
    msg: &str,
    native: bool,
    priority: bool,
    local: std::net::SocketAddrV4,
) {
    if state.borrow().quitting || ws.state() != WebsocketState::Open {
        return;
    }
    // The browser marks automatic retries so a lost close frame cannot
    // undo a stop requested by the desktop user.
    let msg = if let Some(mode) = msg
        .strip_prefix("resume:")
        .filter(|m| protocol::playback(m).is_some())
    {
        if state.borrow().stopped_by_pc {
            notify_stopped(ws);
            return;
        }
        mode
    } else {
        msg
    };
    if let Some(body) = msg.strip_prefix("diag:") {
        diagnostics::handle(state, ws, body);
        return;
    }
    if let Some(a) = state.borrow_mut().active.as_mut() {
        let Some(sender) = a.sender.as_ref() else {
            ws.send_text("Error: Restoring PC audio.");
            return;
        };
        if ws != &a.ws {
            ws.send_text("Error: Another player is connected.");
            return;
        }
        if let Some(id) = msg
            .strip_prefix("ping:")
            .and_then(|s| s.parse::<u32>().ok())
        {
            a.last = Instant::now();
            ws.send_text(&format!("pong:{id}"));
        } else if let Some(seq) = msg.strip_prefix("ack:").and_then(|s| s.parse::<u32>().ok()) {
            a.flow.acknowledge(seq);
        } else if a.rtp.is_some() && (msg.starts_with("v=0") || msg == "resync") {
            let _ = sender.try_send(msg.to_owned());
        }
        return;
    }
    let Some((msg, video, eq)) = protocol::playback(msg) else {
        return;
    };
    let mode = msg.to_owned();
    let (sender, rx) = mpsc::sync_channel(1);
    #[allow(deprecated)]
    let (tx, frames) =
        glib::MainContext::sync_channel(glib::Priority::DEFAULT, if video { 8 } else { 40 });
    let rtp = protocol::opus_bitrate(msg).map(|_| Arc::new(network::RtpMonitor::default()));
    let capture = Capture {
        local,
        native,
        video,
        eq,
        priority,
        rtp: rtp.clone(),
    };
    let worker = thread::spawn(move || {
        let mut warnings = Vec::new();
        let result = capture::stream(&mode, capture, rx, &tx, &mut warnings);
        (result, warnings)
    });
    state.borrow_mut().warning = None;
    state.borrow_mut().stopped_by_pc = false;
    state.borrow_mut().active = Some(Active {
        indicator: None,
        levels: [0; 40],
        new_levels: false,
        rtp,
        network: if protocol::adaptive(msg) {
            network::Monitor::new(ws)
        } else {
            network::Monitor::default()
        },
        codec: msg.to_owned(),
        speaker_eq: eq,
        native,
        sharing: None,
        frames: None,
        ws: ws.clone(),
        sender: Some(sender),
        flow: flow::Flow::new(video),
        worker,
        last: Instant::now(),
    });
    let weak = Rc::downgrade(state);
    let socket = ws.clone();
    let epoch = Instant::now();
    let mut stamp = Vec::<u8>::with_capacity(8192);
    let id = frames.attach(None, move |frame| {
        let Some(st) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if socket.state() != WebsocketState::Open {
            if let Some(a) = st.borrow_mut().active.as_mut() {
                a.frames = None;
            }
            return glib::ControlFlow::Break;
        }
        match frame {
            Frame::Started => indicator::show(&st, &socket),
            Frame::Levels(levels) => {
                if let Some(a) = st.borrow_mut().active.as_mut() {
                    a.levels = levels;
                    a.new_levels = true;
                }
            }
            Frame::Audio(packet, captured, count) => {
                let mut session = st.borrow_mut();
                let Some(a) = session.active.as_mut() else {
                    return glib::ControlFlow::Break;
                };
                let ready = a.flow.write_packet(
                    &mut stamp,
                    epoch,
                    captured,
                    count,
                    packet.age_ms,
                    &packet.data,
                );
                let request_ack = a.flow.take_ack_request();
                if request_ack {
                    a.network.request_ack();
                }
                drop(session);
                if !ready {
                    // One explicit request per stall, even if iOS has suspended timers.
                    if request_ack {
                        socket.send_text("ack?");
                    }
                    return glib::ControlFlow::Continue;
                }
                // libsoup copies the bytes before returning. Only the main thread owns the socket.
                unsafe {
                    soup::ffi::soup_websocket_connection_send_binary(
                        socket.as_ptr(),
                        stamp.as_ptr().cast(),
                        stamp.len(),
                    )
                }
            }
            Frame::Offer(s) => socket.send_text(&s),
        }
        glib::ControlFlow::Continue
    });
    state.borrow_mut().active.as_mut().unwrap().frames = Some(id);
}
