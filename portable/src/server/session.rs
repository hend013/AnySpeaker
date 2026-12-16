//! A page keeps its pairing socket while its playback socket can come and go.
use super::Server;
use crate::{
    audio::{Packet, Pipeline},
    flow::Flow,
    mixer::Level,
    network::{self, Connection},
    player::ThemeSubscription,
    protocol, report,
    rtc::Peer,
    transport::{Monitor, RtpMonitor},
    Result,
};
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::timeout,
};

async fn send(ws: &mut WebSocket, msg: Message) -> Result<()> {
    timeout(Duration::from_secs(2), ws.send(msg))
        .await
        .map_err(|_| "Player timed out")?
        .map_err(|_| "Player disconnected".to_string())
}

async fn text(ws: &mut WebSocket, msg: impl Into<String>) -> Result<()> {
    send(ws, Message::Text(msg.into().into())).await
}

async fn stopped(ws: &mut WebSocket) {
    let _ = text(ws, "stopped").await;
    let _ = send(
        ws,
        Message::Close(Some(CloseFrame {
            code: 4001,
            reason: "stopped".into(),
        })),
    )
    .await;
}

async fn disconnected(ws: &mut WebSocket) {
    let _ = send(
        ws,
        Message::Close(Some(CloseFrame {
            code: protocol::DISCONNECTED,
            reason: protocol::DISCONNECT_REASON.into(),
        })),
    )
    .await;
}

fn switch(server: &Server, token: &str) {
    let control = server.control.clone();
    let mut state = control.sessions.lock().unwrap();
    let Some(listener) = state
        .listeners
        .iter_mut()
        .find(|l| l.id == token && !l.closing)
    else {
        return;
    };
    // If two switches overlap, the intermediate stream's first packet
    // must not release the hold before the final choice takes over.
    listener.superseded = true;
    if !listener.has_audio {
        return;
    }
    let Some(pair) = state.pairs.get_mut(token) else {
        return;
    };
    if pair.stopped || pair.handoff.is_some() {
        return;
    }
    let Some(hold) = server.engine.hold() else {
        return;
    };
    let (cancel, cancelled) = oneshot::channel();
    pair.handoff = Some(cancel);
    state.holds += 1;
    drop(state);

    // The old listener can now leave normally. The replacement may need
    // to negotiate WebRTC or fall back to Adaptive before it acquires audio.
    let token = token.to_owned();
    tokio::spawn(async move {
        let _ = timeout(protocol::SWITCH_TIMEOUT, cancelled).await;
        // The last subscriber may need to wait for pactl to restore audio.
        // Never block the registry, the UI or a socket task on that work.
        let result = tokio::task::spawn_blocking(move || hold.release())
            .await
            .unwrap_or_else(|_| Err("Audio worker stopped".into()));
        let mut state = control.sessions.lock().unwrap();
        state.holds -= 1;
        if let Some(pair) = state.pairs.get_mut(&token) {
            // An earlier release may race with a later preset change.
            if pair
                .handoff
                .as_ref()
                .is_some_and(oneshot::Sender::is_closed)
            {
                pair.handoff = None;
            }
        }
        if let Err(error) = result {
            state.error = Some(error);
        }
    });
}

async fn pair(server: &Server, ws: &mut WebSocket, remote: IpAddr, ticket: Option<&str>) {
    let control = &server.control;
    let token = protocol::pair_token();
    let result = control
        .sessions
        .lock()
        .unwrap()
        .pair(token.clone(), remote, ticket);
    let mut disconnect = match result {
        Ok(rx) => rx,
        Err(why) => {
            let _ = text(ws, why).await;
            return;
        }
    };
    if text(ws, format!("paired:{token}")).await.is_ok() {
        let mut deadline = tokio::time::Instant::now() + Duration::from_secs(9);
        let mut appearance = control.appearance.subscribe();
        let mut theme = ThemeSubscription::default();
        let mut mixer = false;
        let mut now = false;
        let mut tick = tokio::time::interval(Duration::from_millis(40));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let command = tokio::select! {
                _ = disconnect.changed() => break,
                _ = tokio::time::sleep_until(deadline) => break,
                _ = appearance.changed(), if theme.active() => {
                    if let Some(reply) = theme.update(control.browser_theme()) {
                        if text(ws, reply).await.is_err() {
                            break;
                        }
                    }
                    continue;
                }
                _ = tick.tick(), if mixer || now => None,
                msg = ws.recv() => match msg {
                    Some(Ok(Message::Text(message))) => Some(message),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => break,
                }
            };
            let reply = match command.as_deref() {
                Some("switch") => {
                    switch(server, &token);
                    Some("switch:ready".into())
                }
                Some("switch:cancel") => {
                    if let Some(pair) = control.sessions.lock().unwrap().pairs.get_mut(&token) {
                        pair.handoff = None;
                    }
                    None
                }
                Some("now") => {
                    let mut state = control.sessions.lock().unwrap();
                    let Some(pair) = state.pairs.get_mut(&token) else {
                        break;
                    };
                    now = true;
                    pair.now.requested = true;
                    state.refresh_sharing();
                    state.now_message(&token)
                }
                Some(request @ ("theme" | "appearance")) => {
                    theme.subscribe(request, control.browser_theme())
                }
                Some(message) if message.starts_with("ping:") => {
                    let Ok(id) = message[5..].parse::<u32>() else {
                        continue;
                    };
                    deadline = tokio::time::Instant::now() + Duration::from_secs(9);
                    Some(format!("pong:{id}"))
                }
                message => {
                    // Read the channel under the registry lock but release it
                    // before any network I/O, including a slow device's write.
                    let mut state = control.sessions.lock().unwrap();
                    let Some(pair) = state.pairs.get_mut(&token) else {
                        break;
                    };
                    let channel = &mut pair.channel;
                    if let Some(message) = message {
                        mixer |= message == "mixer";
                        channel.receive(message)
                    } else {
                        channel.sync().or_else(|| state.now_message(&token))
                    }
                }
            };
            if let Some(reply) = reply {
                if text(ws, reply).await.is_err() {
                    break;
                }
            }
        }
    }
    // The PC may have removed the pairing while a mixer command was in flight.
    if !control.sessions.lock().unwrap().pairing_lost(&token) {
        disconnected(ws).await;
    }
}

pub(super) async fn run(server: Server, mut ws: WebSocket, connection: Connection) {
    let Ok(Some(Ok(Message::Text(first)))) = timeout(Duration::from_secs(30), ws.recv()).await
    else {
        return;
    };
    let ticket = first.strip_prefix("rejoin:");
    if first == "pair" || ticket.is_some() {
        return pair(&server, &mut ws, connection.remote.ip(), ticket).await;
    }
    let Some((token, first)) = protocol::listen(&first) else {
        let _ = text(&mut ws, protocol::LOST_PAIR).await;
        return;
    };
    let resume = first.strip_prefix("resume:");
    let Some((mode, video, eq, gain, sync)) = protocol::start(resume.unwrap_or(first)) else {
        return;
    };
    let control = &server.control;
    let (admission, stop, prefs) = {
        let mut state = control.sessions.lock().unwrap();
        (
            state.register(token, mode, resume.is_some(), gain, connection.remote.ip()),
            control.stop.subscribe(),
            state.preferences,
        )
    };
    let (id, gain, mut disconnect) = match admission {
        Ok(admitted) => admitted,
        Err("stopped") => {
            stopped(&mut ws).await;
            return;
        }
        Err(why) => {
            let _ = text(&mut ws, why).await;
            return;
        }
    };
    let priority = prefs.priority
        && connection
            .tcp
            .as_deref()
            .is_some_and(|s| network::request_priority(s.into(), network::CS4));
    let network = Monitor::from_socket(connection.tcp, priority);
    let bitrate = protocol::opus_bitrate(mode);
    let (tx, rx) = mpsc::channel(if bitrate.is_some() {
        2
    } else if video {
        8
    } else {
        40
    });
    let requested_rate = Arc::new(AtomicU32::new(bitrate.unwrap_or_default()));
    let encoder_rate = requested_rate.clone();
    let (cancel, cancelled) = oneshot::channel();
    let owned = mode.to_owned();
    let capture = server.capture;
    let engine = server.engine.clone();
    let volume = gain.clone();
    let mut worker = None;
    let start_capture = || {
        worker = Some(tokio::task::spawn_blocking(move || {
            engine.run(
                capture,
                Pipeline::new(&owned, video, eq, tx)?
                    .with_volume(gain)
                    .with_rate(encoder_rate),
                cancelled,
                prefs.capture,
            )
        }));
    };
    let mut stream = Stream {
        id: &id,
        server: &server,
        remote: connection.remote.ip(),
        network,
        rtp: RtpMonitor::default(),
        stages: network::Stages::default(),
        priority: prefs.priority,
        stop,
        legacy: token.is_none(),
        mode,
        requested_rate,
        sync,
        eq,
        volume,
        flow: Flow::new(video),
        rtc: None,
        epoch: if sync {
            protocol::epoch()
        } else {
            Instant::now()
        },
        sharing: None,
        last_save: None,
    };
    // Don't wait for an in-flight offer or media write to complete after
    // the PC has removed this page.
    let result = tokio::select! {
        biased;
        signal = disconnect.changed() => {
            if signal.is_err() {
                text(&mut ws, protocol::LOST_PAIR).await
            } else {
                if stream.legacy {
                    stopped(&mut ws).await;
                } else {
                    disconnected(&mut ws).await;
                }
                Ok(())
            }
        }
        result = stream.run(&mut ws, rx, start_capture) => result,
    };
    drop(stream);
    {
        let mut state = control.sessions.lock().unwrap();
        state.listener(&id).closing = true;
        state.refresh_sharing();
    }
    drop(cancel);
    let audio = match worker {
        Some(worker) => worker
            .await
            .unwrap_or_else(|_| Err("Audio worker stopped".into())),
        None => Ok(()),
    };
    let error = [audio.err(), result.err()]
        .into_iter()
        .flatten()
        .find(|msg| {
            ![
                "Listener disconnected",
                "Player disconnected",
                "Player timed out",
            ]
            .contains(&msg.as_str())
        });
    {
        let mut state = control.sessions.lock().unwrap();
        state.listeners.retain(|l| l.id != id);
        if token.is_none() {
            state.pairs.remove(&id);
        }
        if error.is_some() {
            state.error = error.clone();
        }
    }
    if let Some(error) = error {
        eprintln!("AnySpeaker: {error}");
        let _ = text(
            &mut ws,
            "Error: Could not stream audio. Check AnySpeaker on your computer.",
        )
        .await;
    }
}

struct Stream<'a> {
    id: &'a str,
    server: &'a Server,
    remote: IpAddr,
    network: Monitor,
    rtp: RtpMonitor,
    stages: network::Stages,
    priority: bool,
    stop: watch::Receiver<u64>,
    legacy: bool,
    mode: &'a str,
    requested_rate: Arc<AtomicU32>,
    sync: bool,
    eq: bool,
    volume: Level,
    flow: Flow,
    rtc: Option<Peer>,
    epoch: Instant,
    sharing: Option<Instant>,
    last_save: Option<Instant>,
}

impl Stream<'_> {
    async fn offer(&mut self, ws: &mut WebSocket) -> Result<()> {
        // Release the previous WebRTC session before resync.
        if self.rtc.take().is_some() {
            self.rtp.resync();
        }
        let (rtc, offer) = Peer::new(self.server.local, self.remote, self.priority).await?;
        self.rtc = Some(rtc);
        text(ws, offer).await
    }

    async fn run(
        &mut self,
        ws: &mut WebSocket,
        mut rx: mpsc::Receiver<Packet>,
        start_capture: impl FnOnce(),
    ) -> Result<()> {
        let sessions = &self.server.control.sessions;
        let mut start_capture = Some(start_capture);
        let mut first_packet = true;
        let mut last_ping = Instant::now();
        let mut controls = crate::controls::Controls::default();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut resynced: Option<Instant> = None;
        let mut changed_rate: Option<Instant> = None;
        let mut confirm_rate = false;
        if protocol::opus_bitrate(self.mode).is_some() {
            self.offer(ws).await?;
        }
        loop {
            // Keep the PC output untouched until ICE and DTLS are ready.
            // Resync reuses the running worker and discards interim audio.
            let ready = self.rtc.as_ref().is_none_or(Peer::is_connected);
            if !ready && resynced.unwrap_or(self.epoch).elapsed() > Duration::from_secs(10) {
                return Err("WebRTC timed out. Select Adaptive.".into());
            }
            if let Some(start) = start_capture.take() {
                if ready && sessions.lock().unwrap().begin_capture(self.id) {
                    start();
                    controls.started(sessions.lock().unwrap().sharing.target());
                } else {
                    // Keep the sender alive until negotiation or Stop completes.
                    start_capture = Some(start);
                }
            }
            let deadline = last_ping + Duration::from_secs(9);
            tokio::select! {
                _ = tick.tick() => {
                    if let Some(reply) = controls.reply() {
                        text(ws, reply).await?;
                    }
                    let active = if let Some(peer) = &self.rtc {
                        self.rtp.high_priority.store(peer.prioritised(), Ordering::Relaxed);
                        peer.prioritised()
                    } else {
                        self.network.tick();
                        self.network.priority
                    };
                    let mut state = sessions.lock().unwrap();
                    let listener = state.listener(self.id);
                    listener.tcp = self.network.latest;
                    listener.priority_active = active;
                }
                _ = self.stop.changed() => {
                    stopped(ws).await;
                    return Ok(());
                }
                _ = tokio::time::sleep_until(deadline.into()) => return Ok(()),
                result = async {
                    match &mut self.rtc {
                        Some(peer) => peer.drive_once().await,
                        None => std::future::pending().await,
                    }
                } => if !result? { return Ok(()); },
                packet = rx.recv() => {
                    let Some(packet) = packet else { return Ok(()) };
                    if first_packet {
                        first_packet = false;
                        let mut state = sessions.lock().unwrap();
                        let listener = state.listener(self.id);
                        listener.has_audio = true;
                        if !listener.superseded {
                            if let Some(pair) = state.pairs.get_mut(self.id) {
                                pair.handoff = None;
                            }
                        }
                    }
                    if self.rtc.as_ref().is_none_or(Peer::is_connected) {
                        // Only acknowledge a rate once the encoder has actually applied it.
                        if confirm_rate && packet.bitrate == self.requested_rate.load(Ordering::Relaxed) {
                            text(ws, format!("bitrate:{}", packet.bitrate)).await?;
                            confirm_rate = false;
                        }
                        self.packet(ws, packet).await?;
                    }
                }
                msg = ws.recv() => {
                    let msg = match msg {
                        Some(Ok(Message::Text(data))) => data,
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                        _ => return Ok(()),
                    };
                    if let Some(id) = msg.strip_prefix("ping:").and_then(|s| s.parse::<u32>().ok()) {
                        last_ping = Instant::now();
                        text(ws, format!("pong:{id}")).await?;
                    } else if self.sync && msg.starts_with("clock:") {
                        if let Some(reply) = protocol::clock_reply(&msg) {
                            text(ws, reply).await?;
                        }
                    } else if let Some(rate) = protocol::bitrate(self.mode, &msg) {
                        if ready && changed_rate.is_none_or(|last| last.elapsed() >= Duration::from_secs(1)) {
                            self.requested_rate.store(rate, Ordering::Relaxed);
                            changed_rate = Some(Instant::now());
                            confirm_rate = true;
                        }
                    } else if let Some(seq) = msg.strip_prefix("ack:").and_then(|s| s.parse::<u32>().ok()) {
                        self.flow.acknowledge(seq);
                    } else if let Some(body) = msg.strip_prefix("diag:") {
                        self.diagnostics(ws, body).await?;
                    } else if let Some(percent) = protocol::volume(&msg) {
                        self.volume.set(percent);
                        text(ws, format!("volume:{percent}")).await?;
                    } else if msg.starts_with("media:seek:") && !self.legacy {
                        let mut state = sessions.lock().unwrap();
                        if state.streaming(self.id) && state.pairs.contains_key(self.id) {
                            state.sharing.seek(&msg);
                        }
                    } else if msg.starts_with("media:") {
                        let state = sessions.lock().unwrap();
                        controls.request(&msg, state.sharing.target(), state.streaming(self.id));
                    } else if let Some(peer) = self.rtc.as_mut() {
                        if msg.starts_with("v=0") {
                            peer.answer(&msg)?;
                        } else if msg == "resync"
                            && resynced.is_none_or(|last| last.elapsed() >= Duration::from_secs(45))
                        {
                            self.offer(ws).await?;
                            resynced = Some(Instant::now());
                            confirm_rate = self.mode == "rtc256";
                        }
                    }
                }
            }
        }
    }

    async fn packet(&mut self, ws: &mut WebSocket, packet: Packet) -> Result<()> {
        let measure = self.sharing.is_some_and(|since| packet.captured >= since);
        if measure {
            self.stages.observe(
                packet.interval,
                packet.ready.saturating_duration_since(packet.captured),
                packet.skipped_packets,
                if packet.bitrate == 0 {
                    protocol::opus_bitrate(self.mode)
                } else {
                    Some(packet.bitrate)
                },
            );
        }
        // Dispatch audio before the optional visualiser update, as in GTK.
        if let Some(peer) = self.rtc.as_mut() {
            let stale = packet.captured.elapsed() > crate::rtc::MAX_QUEUE;
            if measure {
                self.stages.dispatch(packet.ready.elapsed(), stale);
            }
            if stale {
                return Ok(());
            }
            peer.write(packet.data, packet.captured, &self.rtp)?;
        } else {
            self.flow
                .skip_audio(packet.skipped_packets, packet.skipped_frames);
            let mut data = Vec::new();
            let send_packet = self.flow.write_packet(
                &mut data,
                self.epoch,
                packet.captured,
                packet.frames,
                None,
                &packet.data,
            );
            if measure {
                self.stages.dispatch(packet.ready.elapsed(), !send_packet);
            }
            if send_packet {
                if self.sync {
                    // The recorder reads exactly 480 stereo frames at 48 kHz.
                    let first = packet
                        .captured
                        .saturating_duration_since(self.epoch)
                        .saturating_sub(Duration::from_millis(10))
                        .as_millis() as u32;
                    data[..4].copy_from_slice(&first.to_le_bytes());
                }
                send(ws, Message::Binary(data.into())).await?;
            } else if self.flow.take_ack_request() {
                self.network.request_ack();
                text(ws, "ack?").await?;
            }
        }
        if let Some(levels) = packet.spectrum {
            self.server
                .control
                .sessions
                .lock()
                .unwrap()
                .listener(self.id)
                .levels = levels;
            if !self.flow.under_pressure() && !self.network.busy() {
                let bars: String = levels.iter().map(|v| char::from(33 + *v)).collect();
                text(ws, format!("viz:{bars}")).await?;
            } else {
                self.network.skip_visualiser();
            }
        }
        Ok(())
    }

    async fn diagnostics(&mut self, ws: &mut WebSocket, body: &str) -> Result<()> {
        match body {
            "on" => {
                if self.sharing.is_none() {
                    self.sharing = Some(Instant::now());
                    self.stages.sharing(true);
                    self.network.sharing(self.rtc.is_none());
                    self.rtp.sharing(self.rtc.is_some());
                }
                return Ok(());
            }
            "off" => {
                self.sharing = None;
                self.stages.sharing(false);
                self.network.sharing(false);
                self.rtp.sharing(false);
                return Ok(());
            }
            _ => {}
        }
        let Some(start) = self.sharing else {
            return Ok(());
        };
        if self
            .last_save
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return Ok(());
        }
        let Some(report) = report::Report::parse(body, self.mode) else {
            return Ok(());
        };
        self.last_save = Some(Instant::now());
        let stages: network::StageReport = self.stages.take();
        let mut line = serde_json::json!({
            "stages":stages,
            "capture":self.server.control.snapshot().preferences.capture.name(),
            "version":env!("CARGO_PKG_VERSION"),"codec":self.mode,"speaker_eq":self.eq,
            "sharing_ms":start.elapsed().as_millis(),
            "timestamp_ms":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
            "report":report,
        });
        if let Some(tcp) = self.network.take_report() {
            line["tcp"] = serde_json::json!(tcp);
        }
        if let Some(rtp) = self.rtp.take_report() {
            line["rtp"] = serde_json::json!(rtp);
        }
        let ok = tokio::task::spawn_blocking(move || {
            crate::directory()
                .is_some_and(|dir| report::append(&dir, format!("{line}\n").as_bytes()).is_ok())
        })
        .await
        .unwrap_or(false);
        text(ws, if ok { "diag:saved" } else { "diag:failed" }).await
    }
}
