//! One paired listener, from the playback command through route restoration.
use super::Server;
use crate::{
    audio::{Packet, Pipeline},
    flow::Flow,
    network::{self, Connection},
    protocol, report,
    rtc::Peer,
    transport::{Monitor, RtpMonitor},
    Result,
};
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use std::{
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::{mpsc, watch},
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

struct Cancel(Arc<AtomicBool>);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub(super) async fn run(server: Server, mut ws: WebSocket, connection: Connection) {
    let Ok(Some(Ok(Message::Text(first)))) = timeout(Duration::from_secs(30), ws.recv()).await
    else {
        return;
    };
    let resume = first.strip_prefix("resume:");
    let Some((mode, video, eq)) = protocol::playback(resume.unwrap_or(&first)) else {
        return;
    };
    let control = &server.control;
    let stop = control.stop.subscribe();
    let refused = {
        let mut state = control.status.lock().unwrap();
        if state.quitting || (resume.is_some() && state.stopped) {
            Some("stopped")
        } else if state.restoring {
            Some("Error: Restoring PC audio.")
        } else if state.playing.is_some() {
            Some("Error: Another player is connected.")
        } else {
            state.playing = Some(mode.into());
            state.error = None;
            state.stopped = false;
            None
        }
    };
    if let Some(why) = refused {
        if why == "stopped" {
            stopped(&mut ws).await;
        } else {
            let _ = text(&mut ws, why).await;
        }
        return;
    }
    // Settings cannot change while this listener owns the session.
    let prefs = control.snapshot().preferences;
    let priority = prefs.priority
        && connection
            .tcp
            .as_deref()
            .is_some_and(|s| network::request_priority(s.into(), network::CS4));
    let network = Monitor::from_socket(connection.tcp, priority);
    let (tx, rx) = mpsc::channel(if video { 8 } else { 40 });
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let flag = cancel.0.clone();
    let owned = mode.to_owned();
    let capture = server.capture;
    let worker = tokio::task::spawn_blocking(move || {
        capture(Pipeline::new(&owned, video, eq, tx)?, &flag, prefs.capture)
    });
    let mut stream = Stream {
        server: &server,
        remote: connection.remote.ip(),
        network,
        rtp: RtpMonitor::default(),
        priority: prefs.priority,
        stop,
        mode,
        eq,
        flow: Flow::new(video),
        rtc: None,
        epoch: Instant::now(),
        sharing: None,
        last_save: None,
    };
    let result = stream.run(&mut ws, rx).await;
    control.status.lock().unwrap().restoring = true;
    drop(cancel);
    let audio = worker
        .await
        .unwrap_or_else(|_| Err("Audio worker stopped".into()));
    let error = [audio.err(), result.err()]
        .into_iter()
        .flatten()
        .find(|msg| !["Listener disconnected", "Player disconnected"].contains(&msg.as_str()));
    {
        let mut state = control.status.lock().unwrap();
        state.playing = None;
        state.restoring = false;
        state.levels = [0; 40];
        state.tcp = None;
        state.priority_active = false;
        state.error = error.clone();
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
    server: &'a Server,
    remote: IpAddr,
    network: Monitor,
    rtp: RtpMonitor,
    priority: bool,
    stop: watch::Receiver<u64>,
    mode: &'a str,
    eq: bool,
    flow: Flow,
    rtc: Option<Peer>,
    epoch: Instant,
    sharing: Option<Instant>,
    last_save: Option<Instant>,
}

impl Stream<'_> {
    async fn offer(&mut self, ws: &mut WebSocket) -> Result<()> {
        // Release the previous UDP socket before reusing the same port on resync.
        if self.rtc.take().is_some() {
            self.rtp.resync();
        }
        let (rtc, offer) = Peer::new(self.server.local, self.remote, self.priority).await?;
        self.rtc = Some(rtc);
        text(ws, offer).await
    }

    async fn run(&mut self, ws: &mut WebSocket, mut rx: mpsc::Receiver<Packet>) -> Result<()> {
        let mut last_ping = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut resynced: Option<Instant> = None;
        if protocol::opus_bitrate(self.mode).is_some() {
            self.offer(ws).await?;
        }
        loop {
            let deadline = last_ping + Duration::from_secs(9);
            tokio::select! {
                _ = tick.tick() => {
                    let active = if let Some(peer) = &self.rtc {
                        self.rtp.high_priority.store(peer.prioritised(), Ordering::Relaxed);
                        peer.prioritised()
                    } else {
                        self.network.tick();
                        self.network.priority
                    };
                    let mut state = self.server.control.status.lock().unwrap();
                    state.tcp = self.network.latest;
                    state.priority_active = active;
                }
                _ = self.stop.changed() => {
                    stopped(ws).await;
                    return Ok(());
                }
                _ = tokio::time::sleep_until(deadline.into()) => return Ok(()),
                result = async {
                    match &mut self.rtc {
                        Some(peer) => peer.drive().await,
                        None => std::future::pending().await,
                    }
                } => return result,
                packet = rx.recv() => {
                    let Some(packet) = packet else { return Ok(()) };
                    self.packet(ws, packet).await?;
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
                    } else if let Some(seq) = msg.strip_prefix("ack:").and_then(|s| s.parse::<u32>().ok()) {
                        self.flow.acknowledge(seq);
                    } else if let Some(body) = msg.strip_prefix("diag:") {
                        self.diagnostics(ws, body).await?;
                    } else if let Some(peer) = self.rtc.as_mut() {
                        if msg.starts_with("v=0") {
                            peer.answer(&msg)?;
                        } else if msg == "resync"
                            && resynced.is_none_or(|last| last.elapsed() >= Duration::from_secs(45))
                        {
                            self.offer(ws).await?;
                            resynced = Some(Instant::now());
                        }
                    }
                }
            }
        }
    }

    async fn packet(&mut self, ws: &mut WebSocket, packet: Packet) -> Result<()> {
        if let Some(levels) = packet.spectrum {
            self.server.control.status.lock().unwrap().levels = levels;
            if !self.flow.under_pressure() && !self.network.busy() {
                let bars: String = levels.iter().map(|v| char::from(33 + *v)).collect();
                text(ws, format!("viz:{bars}")).await?;
            } else {
                self.network.skip_visualiser();
            }
        }
        if let Some(peer) = self.rtc.as_mut() {
            return peer.write(packet, &self.rtp);
        }
        let mut data = Vec::new();
        if self.flow.write_packet(
            &mut data,
            self.epoch,
            packet.captured,
            packet.frames,
            None,
            &packet.data,
        ) {
            send(ws, Message::Binary(data.into())).await?;
        } else if self.flow.take_ack_request() {
            self.network.request_ack();
            text(ws, "ack?").await?;
        }
        Ok(())
    }

    async fn diagnostics(&mut self, ws: &mut WebSocket, body: &str) -> Result<()> {
        match body {
            "on" => {
                if self.sharing.is_none() {
                    self.sharing = Some(Instant::now());
                    self.network.sharing(self.rtc.is_none());
                    self.rtp.sharing(self.rtc.is_some());
                }
                return Ok(());
            }
            "off" => {
                self.sharing = None;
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
        let mut line = serde_json::json!({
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
