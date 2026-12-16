//! GTK session state and dispatch. Only the GTK thread owns the WebSockets.
#[cfg(test)]
mod bench;
#[cfg(test)]
mod browser;
mod capture;
mod diagnostics;
#[cfg(test)]
mod tests;
#[cfg(test)]
use std::sync::mpsc;

use crate::{
    flow,
    mixer::{Channel, Level},
    network,
    player::{Theme, ThemeSubscription},
    protocol, Result,
};
use capture::{Capture, Frame};
pub(super) use diagnostics::directory as diagnostics_directory;
use glib::prelude::ObjectType;
use soup::{WebsocketConnection as Socket, WebsocketState};
use std::{
    cell::RefCell,
    net::{IpAddr, Ipv4Addr},
    rc::{Rc, Weak},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(9);
const UDP_HANDOFF: Duration = Duration::from_secs(5);

// The page stays paired independently of the audio transport. Its random
// token never outlives this socket and cannot refer to another launch.
struct Pair {
    ws: Socket,
    remote: Option<IpAddr>,
    token: String,
    last: Instant,
    stopped: bool,
    udp_timeout: Option<Instant>,
    theme: ThemeSubscription,
    channel: Channel,
    now: crate::now::Subscription,
}

impl Pair {
    fn streaming(&self, active: &[Active]) -> bool {
        active.iter().any(|a| {
            a.sender.is_some()
                && a.started
                && a.number == self.channel.number
                && a.ws.state() == WebsocketState::Open
        })
    }

    fn hold_for_switch(&self, active: &mut [Active]) {
        if self.stopped {
            return;
        }
        let holding = active
            .iter()
            .any(|a| a.number == self.channel.number && a.handoff.borrow().is_some());
        let Some(a) = active.iter_mut().find(|a| {
            a.number == self.channel.number
                && a.sender.is_some()
                && a.ws.state() == WebsocketState::Open
        }) else {
            return;
        };
        // A second tap can arrive just before CaptureStarted. This stream
        // must not release an earlier hold or extend its deadline.
        a.superseded = true;
        if a.started && !holding {
            a.handoff
                .send_replace(Some(Instant::now() + protocol::SWITCH_TIMEOUT));
        }
    }
}

struct Active {
    token: Option<String>,
    last_report: Option<Instant>,
    report_busy: bool,
    controls: crate::controls::Controls,
    number: u64,
    remote: Option<IpAddr>,
    volume: Level,
    levels: tokio::sync::watch::Receiver<[u8; 40]>,
    network: network::Monitor,
    stages: Arc<network::Stages>,
    rtp: Option<Arc<network::RtpMonitor>>,
    udp_fallback: bool,
    started: bool,
    codec: String,
    speaker_eq: bool,
    sync: bool,
    last_rate: Option<Instant>,
    applied_rate: Option<u32>,
    native: bool,
    sharing: Option<Instant>,
    frames: Option<glib::JoinHandle<()>>,
    ws: Socket,
    sender: Option<tokio::sync::mpsc::Sender<String>>,
    handoff: tokio::sync::watch::Sender<Option<Instant>>,
    superseded: bool,
    worker: thread::JoinHandle<(Result<()>, Vec<String>)>,
    flow: flow::Flow,
    last: Instant,
}

impl Active {
    // This worker is only keeping its route alive. It has no audio socket
    // or encoder competing with the replacement for a listener slot.
    fn holding_route(&self) -> bool {
        self.sender.is_none() && self.handoff.borrow().is_some()
    }

    // At most one current visualiser update per poll. A delayed main loop
    // can drain multiple frames without replaying stale graphics.
    fn visualiser(&mut self) -> Option<String> {
        let levels = {
            let latest = self.levels.borrow_and_update();
            if !latest.has_changed() {
                return None;
            }
            *latest
        };
        if self.flow.under_pressure() || self.network.busy() {
            self.network.skip_visualiser();
            return None;
        }
        let mut line = String::with_capacity(44);
        line.push_str("viz:");
        line.extend(
            levels
                .iter()
                .map(|v| char::from(33 + ((*v as u16 * 9 / 10) as u8))),
        );
        Some(line)
    }

    fn detach_frames(&mut self) {
        // Drop the receiver so a worker waiting for queue space can finish.
        if let Some(task) = self.frames.take() {
            task.abort();
        }
    }
}

#[derive(Default)]
pub(super) struct Session {
    log: diagnostics::Log,
    pub(super) wake: Option<Rc<dyn Fn()>>,
    engine: Arc<crate::media::engine::Engine>,
    pub(super) low_power: Arc<std::sync::atomic::AtomicBool>,
    recovery: crate::mixer::Recovery,
    active: Vec<Active>,
    pairs: Vec<Pair>,
    pub(super) sharing: crate::now::Sharing,
    last_number: u64,
    // Only roster, name and playback changes require rebuilding row text.
    pub(super) device_revision: u64,
    quitting: bool,
    pub(super) after_quit: Option<crate::settings::Finish>,
    pub(super) page_opened: bool,
    pub(super) desktop_theme: Theme,
    pub(super) stopped_by_pc: bool,
    pub(super) warning: Option<String>,
}

// Keep the private pairing token out of the UI. Stable numbers keep the
// right slider bound to each listener when someone disconnects or renames.
pub(super) struct Device {
    pub number: u64,
    pub remote: Option<IpAddr>,
    pub label: String,
    pub named: bool,
    pub playing: bool,
}

impl Session {
    pub(super) fn changed(&self) {
        if let Some(wake) = &self.wake {
            wake();
        }
    }

    pub(super) fn needs_poll(&self) -> bool {
        self.quitting || !self.active.is_empty() || !self.pairs.is_empty()
    }

    fn new_channel(&mut self) -> Channel {
        self.last_number += 1;
        Channel::new(self.last_number)
    }

    pub(super) fn devices(&self) -> Vec<Device> {
        let mut rows: Vec<_> = self
            .pairs
            .iter()
            .map(|p| Device {
                number: p.channel.number,
                remote: p.remote,
                label: p.channel.label(),
                named: !p.channel.name.is_empty(),
                playing: self.live().any(|a| a.number == p.channel.number),
            })
            .collect();
        rows.extend(
            self.listeners()
                .filter(|a| a.token.is_none())
                .map(|a| Device {
                    number: a.number,
                    remote: a.remote,
                    label: format!("Device {}", a.number),
                    named: false,
                    playing: a.started,
                }),
        );
        rows.sort_unstable_by_key(|r| r.number);
        rows
    }

    // Negotiating listeners still occupy a slot and can be stopped.
    fn listeners(&self) -> impl Iterator<Item = &Active> {
        self.active.iter().filter(|a| a.sender.is_some())
    }

    fn live(&self) -> impl Iterator<Item = &Active> {
        self.listeners().filter(|a| a.started)
    }

    pub(super) fn active_count(&self) -> usize {
        // Keep Stop available during the gap, counting each device once.
        self.listeners().count()
            + self
                .active
                .iter()
                .filter(|old| {
                    old.holding_route() && !self.listeners().any(|a| a.number == old.number)
                })
                .count()
    }

    pub(super) fn counts(&self) -> (usize, usize) {
        let legacy = self.listeners().filter(|a| a.token.is_none()).count();
        (self.pairs.len() + legacy, self.live().count())
    }

    pub(super) fn status(&self) -> &str {
        match self.live().next() {
            Some(a) if a.applied_rate == Some(128_000) => "rtc",
            Some(a) => &a.codec,
            None if self.active_count() > 0 => "connecting",
            None if self.active.iter().any(|a| a.started) => "stopping",
            None if self.warning.is_some() => "warning",
            None => "idle",
        }
    }

    pub(super) fn udp_warning(&self) -> Option<(u64, Ipv4Addr)> {
        self.live().find_map(|a| match a.remote {
            Some(IpAddr::V4(ip)) if a.udp_fallback && a.ws.state() == WebsocketState::Open => {
                Some((a.number, ip))
            }
            _ => None,
        })
    }

    pub(super) fn tcp(&self) -> Option<(network::Snapshot, bool)> {
        let mut streams = self.live();
        let active = streams.next()?;
        if streams.next().is_some() {
            return None;
        }
        Some((active.network.latest?, active.network.priority))
    }

    pub(super) fn levels(&self) -> [u8; 40] {
        let mut peak = [0; 40];
        for listener in self.live() {
            let levels = *listener.levels.borrow();
            for (band, level) in peak.iter_mut().zip(levels) {
                *band = (*band).max(level);
            }
        }
        peak
    }

    pub(super) fn diagnostics_saved(&self) -> bool {
        self.log.saved
    }
}

pub(super) type State = Rc<RefCell<Session>>;

pub(super) enum StopReason<'a> {
    Desktop,
    RemoveDevice(u64),
    Disconnect(&'a Socket),
}

// Keep stopping workers until their capture pipelines have released the
// shared route. Socket close callbacks can re-enter stop, so close outside
// the RefCell borrow. A phone that stops audio keeps its pairing socket.
pub(super) fn stop(state: &State, reason: StopReason<'_>) {
    let mut closing = Vec::new();
    let removed = {
        let mut session = state.borrow_mut();
        let index = match reason {
            StopReason::Desktop => {
                session.stopped_by_pc = true;
                session.recovery = Default::default();
                for pair in &mut session.pairs {
                    pair.stopped = true;
                    pair.udp_timeout = None;
                }
                None
            }
            StopReason::RemoveDevice(number) => session
                .pairs
                .iter()
                .position(|p| p.channel.number == number),
            StopReason::Disconnect(ws) => session.pairs.iter().position(|p| p.ws == *ws),
        };
        // Revoke the pairing before closing either socket. A delayed Play or
        // resume cannot reuse its token, even while capture is winding down.
        let removed = index.map(|i| {
            let pair = session.pairs.remove(i);
            if matches!(reason, StopReason::Disconnect(_)) && !pair.stopped {
                session.recovery.remember(&pair.channel);
            }
            closing.push(pair.ws);
            pair.channel.number
        });
        for a in &mut session.active {
            let selected = match reason {
                StopReason::Desktop => true,
                StopReason::RemoveDevice(number) => a.number == number,
                StopReason::Disconnect(ws) => a.ws == *ws || Some(a.number) == removed,
            };
            if selected && (!matches!(reason, StopReason::Disconnect(_)) || removed.is_some()) {
                // Only closing the playback socket during an explicit switch
                // can leave a hold. Removing the pairing always releases it.
                a.handoff.send_replace(None);
            }
            if selected && a.sender.take().is_some() {
                a.detach_frames();
                a.controls = Default::default();
                closing.push(a.ws.clone());
            }
        }
        if !closing.is_empty() {
            session.device_revision += 1;
            session.changed();
        }
        // Legacy one-socket players only understand the desktop Stop signal.
        if matches!(reason, StopReason::RemoveDevice(_)) && removed.is_none() && !closing.is_empty()
        {
            session.stopped_by_pc = true;
        }
        removed
    };
    for socket in closing {
        if socket.state() == WebsocketState::Open {
            match reason {
                StopReason::Disconnect(_) => socket.close(1000, None),
                StopReason::RemoveDevice(_) if removed.is_some() => {
                    socket.close(protocol::DISCONNECTED, Some(protocol::DISCONNECT_REASON));
                }
                StopReason::Desktop | StopReason::RemoveDevice(_) => notify_stopped(&socket),
            }
        }
    }
}

fn notify_stopped(ws: &Socket) {
    ws.send_text("stopped");
    ws.close(4001, Some("Stopped on PC"));
}

pub(super) fn request_quit(state: &State) {
    state.borrow_mut().quitting = true;
    state.borrow().changed();
    stop(state, StopReason::Desktop);
    let pairs = std::mem::take(&mut state.borrow_mut().pairs);
    for pair in pairs {
        if pair.ws.state() == WebsocketState::Open {
            pair.ws.close(1001, None);
        }
    }
}

pub(super) fn poll(state: &State) -> glib::ControlFlow {
    let mut expired = Vec::new();
    let mut outgoing = Vec::new();
    let mut finished = Vec::new();
    {
        let mut session = state.borrow_mut();
        session.recovery.purge();
        if session.quitting && session.active.is_empty() {
            drop(session);
            gtk::main_quit();
            return glib::ControlFlow::Break;
        }
        let theme = session.desktop_theme;
        let Session {
            pairs,
            active,
            sharing,
            ..
        } = &mut *session;
        sharing.refresh(pairs.iter().any(|p| p.now.requested && p.streaming(active)));
        for pair in pairs {
            if pair.last.elapsed() > HEARTBEAT_TIMEOUT || pair.ws.state() != WebsocketState::Open {
                expired.push(pair.ws.clone());
                continue;
            }
            if let Some(message) = pair.now.next(sharing, pair.streaming(active)) {
                outgoing.push((pair.ws.clone(), message));
            }
            if let Some(levels) = pair.channel.sync() {
                outgoing.push((pair.ws.clone(), levels));
            }
            if let Some(message) = pair.theme.update(theme) {
                outgoing.push((pair.ws.clone(), message));
            }
        }
        let mut index = 0;
        while index < session.active.len() {
            let a = &mut session.active[index];
            if a.worker.is_finished() {
                finished.push(session.active.remove(index));
                session.device_revision += 1;
                session.changed();
                continue;
            }
            if a.sender.is_some() {
                if a.last.elapsed() > HEARTBEAT_TIMEOUT || a.ws.state() != WebsocketState::Open {
                    expired.push(a.ws.clone());
                } else {
                    a.network.tick();
                    if let Some(line) = a.controls.reply().or_else(|| a.visualiser()) {
                        outgoing.push((a.ws.clone(), line));
                    }
                }
            }
            index += 1;
        }
    }
    for ws in expired {
        stop(state, StopReason::Disconnect(&ws));
    }
    for mut a in finished {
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
    }
    for (ws, line) in outgoing {
        if ws.state() == WebsocketState::Open {
            ws.send_text(&line);
        }
    }
    glib::ControlFlow::Continue
}

fn ping(msg: &str) -> Option<u32> {
    msg.strip_prefix("ping:")?.parse().ok()
}

// A live page has its own stop barrier. Another phone tapping Play must
// never re-enable this page's automatic retries after a desktop Stop.
fn admit(
    session: &mut Session,
    token: Option<&str>,
    resume: bool,
) -> std::result::Result<(), &'static str> {
    if let Some(token) = token {
        let pair = session
            .pairs
            .iter_mut()
            .find(|p| {
                p.token == token
                    && p.last.elapsed() <= HEARTBEAT_TIMEOUT
                    && p.ws.state() == WebsocketState::Open
            })
            .ok_or(protocol::LOST_PAIR)?;
        if resume && pair.stopped {
            return Err("stopped");
        }
        pair.stopped = false;
        if let Some(stream) = session
            .active
            .iter()
            .find(|a| a.token.as_deref() == Some(token) && !a.holding_route())
        {
            return Err(if stream.sender.is_some() {
                protocol::PAIR_BUSY
            } else {
                "Error: Restoring PC audio."
            });
        }
    } else {
        if resume && session.stopped_by_pc {
            return Err("stopped");
        }
        if session.counts().0 >= protocol::MAX_DEVICES {
            return Err(protocol::FULL);
        }
    }
    if session.active.iter().filter(|a| !a.holding_route()).count() >= protocol::MAX_DEVICES {
        return Err("Error: Restoring PC audio.");
    }
    Ok(())
}

pub(super) fn handle(
    state: &State,
    ws: &Socket,
    msg: &str,
    native: bool,
    priority: bool,
    local: std::net::SocketAddrV4,
    remote: Option<IpAddr>,
) {
    if state.borrow().quitting || ws.state() != WebsocketState::Open {
        return;
    }
    let mut session = state.borrow_mut();
    let theme = session.desktop_theme;
    let Session { pairs, active, .. } = &mut *session;
    if let Some(pair) = pairs.iter_mut().find(|p| p.ws == *ws) {
        if msg == "switch" {
            // Acknowledge on the pairing socket before the browser tears
            // down either its WebRTC peer or its Adaptive worker.
            pair.hold_for_switch(active);
            drop(session);
            ws.send_text("switch:ready");
        } else if msg == "switch:cancel" {
            for a in active.iter().filter(|a| a.number == pair.channel.number) {
                a.handoff.send_replace(None);
            }
            session.changed();
        } else if let Some(id) = ping(msg) {
            pair.last = Instant::now();
            drop(session);
            ws.send_text(&format!("pong:{id}"));
        } else if let Some(reply) = pair.theme.subscribe(msg, theme) {
            // This page may have been restored from the browser's page cache.
            drop(session);
            ws.send_text(&reply);
        } else if msg == "now" {
            pair.now.requested = true;
        } else if let Some(reply) = pair.channel.receive(msg) {
            if msg.starts_with("name:") {
                session.device_revision += 1;
            }
            session.changed();
            drop(session);
            ws.send_text(&reply);
        }
        return;
    }
    if let Some(body) = msg.strip_prefix("diag:") {
        drop(session);
        diagnostics::handle(state, ws, body);
        return;
    }
    let Session {
        active,
        pairs,
        sharing,
        ..
    } = &mut *session;
    if let Some(a) = active.iter_mut().find(|a| a.ws == *ws) {
        let Some(sender) = a.sender.as_ref() else {
            return;
        };
        if let Some(id) = ping(msg) {
            a.last = Instant::now();
            drop(session);
            ws.send_text(&format!("pong:{id}"));
        } else if a.sync && msg.starts_with("clock:") {
            drop(session);
            if let Some(reply) = protocol::clock_reply(msg) {
                ws.send_text(&reply);
            }
        } else if protocol::bitrate(&a.codec, msg).is_some()
            && a.last_rate
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            && sender.try_send(msg.to_owned()).is_ok()
        {
            a.last_rate = Some(Instant::now());
        } else if let Some(seq) = msg.strip_prefix("ack:").and_then(|s| s.parse::<u32>().ok()) {
            a.flow.acknowledge(seq);
        } else if let Some(percent) = protocol::volume(msg) {
            a.volume.set(percent);
            session.changed();
            drop(session);
            ws.send_text(&format!("volume:{percent}"));
        } else if msg.starts_with("media:seek:") {
            if a.started && a.token.is_some() {
                sharing.seek(msg);
            }
        } else if msg.starts_with("media:") {
            a.controls.request(msg, sharing.target(), a.started);
        } else if msg == "rtc:timeout" && a.rtp.is_some() && !a.started && a.token.is_some() {
            // A hint for this paired page only. Never accept an address from the browser.
            if let Some(pair) = pairs
                .iter_mut()
                .find(|p| p.channel.number == a.number && p.remote == a.remote && !p.stopped)
            {
                pair.udp_timeout.get_or_insert_with(Instant::now);
            }
        } else if a.rtp.is_some() && (msg.starts_with("v=0") || msg == "resync") {
            let _ = sender.try_send(msg.to_owned());
        }
        return;
    }
    let ticket = msg.strip_prefix("rejoin:");
    if msg == "pair" || ticket.is_some() {
        if let Some(p) = session
            .pairs
            .iter()
            .find(|p| ticket.is_some() && p.channel.reconnect.as_deref() == ticket)
        {
            let error = if p.stopped {
                protocol::LOST_PAIR
            } else {
                protocol::PAIR_BUSY
            };
            drop(session);
            ws.send_text(error);
            return;
        }
        if session.counts().0 >= protocol::MAX_DEVICES {
            drop(session);
            ws.send_text(protocol::FULL);
            return;
        }
        let token = protocol::pair_token();
        let reply = format!("paired:{token}");
        let mut channel = session.new_channel();
        if ticket.is_some_and(|t| !session.recovery.redeem(t, &mut channel)) {
            drop(session);
            ws.send_text(protocol::LOST_PAIR);
            return;
        }
        session.device_revision += 1;
        session.changed();
        session.pairs.push(Pair {
            channel,
            ws: ws.clone(),
            remote,
            token,
            last: Instant::now(),
            stopped: false,
            udp_timeout: None,
            theme: ThemeSubscription::default(),
            now: Default::default(),
        });
        drop(session);
        ws.send_text(&reply);
        return;
    }
    let Some((token, request)) = protocol::listen(msg) else {
        drop(session);
        ws.send_text(protocol::LOST_PAIR);
        return;
    };
    let resume = request.strip_prefix("resume:");
    let Some((msg, video, eq, gain, sync)) = protocol::start(resume.unwrap_or(request)) else {
        return;
    };
    if let Err(error) = admit(&mut session, token, resume.is_some()) {
        drop(session);
        if error == "stopped" {
            notify_stopped(ws);
        } else {
            ws.send_text(error);
        }
        return;
    }
    let (number, volume, udp_fallback) = if let Some(id) = token {
        let pair = session
            .pairs
            .iter_mut()
            .find(|p| p.token == id)
            .expect("admitted pairing");
        pair.now.restart();
        // Only the next admitted stream can inherit the timeout. Failed
        // handoff attempts leave it intact while the old socket retires.
        let udp_fallback = pair
            .udp_timeout
            .take()
            .is_some_and(|t| t.elapsed() <= UDP_HANDOFF)
            && resume.is_some()
            && protocol::adaptive(msg)
            && pair.remote == remote;
        (pair.channel.number, pair.channel.start(gain), udp_fallback)
    } else {
        let mut channel = session.new_channel();
        (channel.number, channel.start(gain), false)
    };
    let mode = msg.to_owned();
    let (sender, rx) = tokio::sync::mpsc::channel(2);
    let (handoff, hold) = tokio::sync::watch::channel(None);
    let (tx, frames) = tokio::sync::mpsc::channel(if video { 8 } else { 40 });
    let rtp = protocol::opus_bitrate(msg).map(|_| Arc::new(network::RtpMonitor::default()));
    let stages = Arc::new(network::Stages::default());
    let (levels_tx, levels) = tokio::sync::watch::channel([0; 40]);
    let capture = Capture {
        engine: session.engine.clone(),
        levels: levels_tx,
        low_power: session.low_power.clone(),
        stages: stages.clone(),
        volume: volume.clone(),
        local,
        remote,
        native,
        video,
        eq,
        priority,
        rtp: rtp.clone(),
    };
    let epoch = Instant::now();
    let worker = thread::spawn(move || {
        let mut warnings = Vec::new();
        let result = capture::stream(&mode, capture, rx, hold, &tx, &mut warnings);
        (result, warnings)
    });
    if session.active.is_empty() {
        session.warning = None;
    }
    if token.is_none() {
        session.stopped_by_pc = false;
    }
    session.device_revision += 1;
    session.changed();
    session.active.push(Active {
        number,
        remote,
        token: token.map(str::to_owned),
        last_report: None,
        report_busy: false,
        controls: Default::default(),
        volume,
        levels,
        udp_fallback,
        started: rtp.is_none(),
        stages,
        rtp,
        network: if protocol::adaptive(msg) {
            network::Monitor::new(ws)
        } else {
            network::Monitor::default()
        },
        codec: msg.to_owned(),
        speaker_eq: eq,
        sync,
        last_rate: None,
        applied_rate: None,
        native,
        sharing: None,
        frames: Some(glib::MainContext::default().spawn_local(deliver_frames(
            Rc::downgrade(state),
            ws.clone(),
            sync,
            epoch,
            frames,
        ))),
        ws: ws.clone(),
        sender: Some(sender),
        handoff,
        superseded: false,
        flow: flow::Flow::new(video),
        worker,
        last: Instant::now(),
    });
}

async fn deliver_frames(
    weak: Weak<RefCell<Session>>,
    socket: Socket,
    sync: bool,
    epoch: Instant,
    mut frames: tokio::sync::mpsc::Receiver<Frame>,
) {
    let mut stamp = Vec::<u8>::new();
    while let Some(frame) = frames.recv().await {
        let Some(st) = weak.upgrade() else {
            break;
        };
        if socket.state() != WebsocketState::Open {
            break;
        }
        match frame {
            Frame::CaptureStarted => {
                let mut session = st.borrow_mut();
                let target = session.sharing.target();
                let Session { active, pairs, .. } = &mut *session;
                if let Some(a) = active.iter_mut().find(|a| a.ws == socket) {
                    let number = a.number;
                    if a.rtp.is_some() {
                        if let Some(pair) = pairs.iter_mut().find(|p| p.channel.number == number) {
                            pair.udp_timeout = None;
                        }
                        a.started = true;
                        a.controls.started(target);
                    }
                    if !a.superseded {
                        for old in active
                            .iter()
                            .filter(|old| old.number == number && old.holding_route())
                        {
                            old.handoff.send_replace(None);
                        }
                    }
                    session.device_revision += 1;
                    session.changed();
                }
            }
            Frame::Audio(packet, skipped, missing) => {
                let mut session = st.borrow_mut();
                let Some(a) = session.active.iter_mut().find(|a| a.ws == socket) else {
                    break;
                };
                a.flow.skip_audio(skipped, missing);
                let ready = a.flow.write_packet(
                    &mut stamp,
                    epoch,
                    packet.ready,
                    packet.frames,
                    Some(
                        packet
                            .ready
                            .saturating_duration_since(packet.first)
                            .as_millis() as u32,
                    ),
                    packet.bytes(),
                );
                if sync && ready {
                    let ms = packet
                        .first
                        .saturating_duration_since(protocol::epoch())
                        .as_millis() as u32;
                    stamp[..4].copy_from_slice(&ms.to_le_bytes());
                }
                a.stages.dispatch(packet.ready.elapsed(), !ready);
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
                    continue;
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
            Frame::Bitrate(rate) => {
                let mut session = st.borrow_mut();
                if let Some(a) = session.active.iter_mut().find(|a| a.ws == socket) {
                    a.applied_rate = Some(rate);
                    session.changed();
                }
                drop(session);
                socket.send_text(&format!("bitrate:{rate}"));
            }
        }
    }
}
