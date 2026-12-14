use crate::{
    audio::{Packet, Pipeline},
    capture,
    flow::Flow,
    protocol::{self, WS_PROTOCOL},
    report,
    rtc::Peer,
    Result, ICON,
};
use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::timeout,
};

#[derive(Clone)]
pub struct Status {
    pub playing: Option<String>,
    pub error: Option<String>,
    pub levels: [u8; 40],
    stopped: bool,
    restoring: bool,
    quitting: bool,
}

#[derive(Clone)]
pub struct Control {
    status: Arc<Mutex<Status>>,
    stop: watch::Sender<u64>,
}

impl Control {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(Status {
                playing: None,
                error: None,
                levels: [0; 40],
                stopped: false,
                restoring: false,
                quitting: false,
            })),
            stop: watch::channel(0).0,
        }
    }
    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    pub fn stop(&self, exit: bool) {
        let mut state = self.status.lock().unwrap();
        state.quitting |= exit;
        state.stopped = true;
        self.stop.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn error(&self, text: String) {
        self.status.lock().unwrap().error = Some(text);
    }
}

pub fn lan() -> Result<Ipv4Addr> {
    let interfaces = if_addrs::get_if_addrs().map_err(|e| e.to_string())?;
    interfaces
        .iter()
        .filter_map(|iface| {
            let IpAddr::V4(ip) = iface.ip() else {
                return None;
            };
            let name = iface.name.to_lowercase();
            if !ip.is_private() || iface.is_p2p || !iface.is_oper_up() {
                return None;
            }
            #[cfg(not(windows))]
            if !["en", "eth", "wl"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
            {
                return None;
            }
            if [
                "virtual",
                "vmware",
                "vethernet",
                "loopback",
                "vpn",
                "zerotier",
                "tailscale",
                "wireguard",
                "docker",
            ]
            .iter()
            .any(|v| name.contains(v))
            {
                return None;
            }
            Some(ip)
        })
        .next()
        .ok_or_else(|| {
            "Connect to a private Wi-Fi or Ethernet network, then reopen AnySpeaker.".into()
        })
}

#[derive(Clone)]
struct Server {
    control: Control,
    local: SocketAddr,
    origin: String,
    capture: fn(Pipeline, &AtomicBool) -> Result<()>,
}

pub async fn start(ip: Ipv4Addr, control: Control) -> Result<String> {
    if !ip.is_private() {
        return Err("A private network address is required".into());
    }
    let listener = TcpListener::bind((ip, protocol::PORT))
        .await
        .map_err(|e| format!("Cannot open port 8090. Close any other copy of AnySpeaker. {e}"))?;
    let page = protocol::page();
    #[cfg(any(windows, target_os = "macos"))]
    let page = page.replace(
        "PC audio will switch to this device.",
        "Audio will also play on your computer.",
    );
    launch(listener, control, capture::run, page)
}

fn launch(
    listener: TcpListener,
    control: Control,
    capture: fn(Pipeline, &AtomicBool) -> Result<()>,
    page: String,
) -> Result<String> {
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    let origin = format!("http://{local}");
    let path = format!("/{}", uuid::Uuid::new_v4().simple());
    let link = format!("{origin}{path}/?v=3");
    let server = Server {
        control: control.clone(),
        origin,
        local,
        capture,
    };
    let page = axum::body::Bytes::from(page);
    let app = Router::new()
        .route(
            &format!("{path}/"),
            get(move || async move { asset("text/html; charset=utf-8", page) }),
        )
        .route(
            "/anyspeaker.png",
            get(|| async { asset("image/png", ICON) }),
        )
        .route(
            &format!("{path}/opus.wasm"),
            get(|| async {
                asset(
                    "application/wasm",
                    &include_bytes!("../../assets/opus.wasm")[..],
                )
            }),
        )
        .route(
            &format!("{path}/opus-LICENSE.txt"),
            get(|| async {
                asset(
                    "text/plain; charset=utf-8",
                    include_str!("../../assets/opus-LICENSE.txt"),
                )
            }),
        )
        .route(&format!("{path}-stream"), get(upgrade))
        .with_state(server);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        {
            control.error(e.to_string());
        }
    });
    Ok(link)
}

fn asset(mime: &'static str, body: impl IntoResponse) -> Response {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        body,
    )
        .into_response()
}

async fn upgrade(
    State(server): State<Server>,
    ConnectInfo(remote): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let ws = ws
        .protocols([WS_PROTOCOL])
        .max_message_size(65536)
        .max_frame_size(65536);
    if headers.get(header::ORIGIN).and_then(|x| x.to_str().ok()) != Some(server.origin.as_str())
        || ws.selected_protocol().is_none()
        || !matches!(remote.ip(),IpAddr::V4(ip) if ip.is_private() || (ip.is_loopback() && server.local.ip().is_loopback()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| session(server, socket, remote.ip()))
}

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

async fn session(server: Server, mut ws: WebSocket, remote: IpAddr) {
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
    let (tx, rx) = mpsc::channel(if video { 8 } else { 40 });
    let cancel = Cancel(Arc::new(AtomicBool::new(false)));
    let flag = cancel.0.clone();
    let owned = mode.to_owned();
    let capture = server.capture;
    let worker =
        tokio::task::spawn_blocking(move || capture(Pipeline::new(&owned, video, eq, tx)?, &flag));
    let mut stream = Stream {
        server: &server,
        remote,
        stop,
        mode,
        eq,
        video,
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
    stop: watch::Receiver<u64>,
    mode: &'a str,
    eq: bool,
    video: bool,
    flow: Flow,
    rtc: Option<Peer>,
    epoch: Instant,
    sharing: Option<Instant>,
    last_save: Option<Instant>,
}

impl Stream<'_> {
    async fn offer(&mut self, ws: &mut WebSocket) -> Result<()> {
        // Release the previous UDP socket before reusing the same port on resync.
        self.rtc.take();
        let (rtc, offer) = Peer::new(self.server.local, self.remote).await?;
        self.rtc = Some(rtc);
        text(ws, offer).await
    }

    async fn run(&mut self, ws: &mut WebSocket, mut rx: mpsc::Receiver<Packet>) -> Result<()> {
        let mut last_ping = Instant::now();
        let mut resynced: Option<Instant> = None;
        if protocol::opus_bitrate(self.mode).is_some() {
            self.offer(ws).await?;
        }
        loop {
            tokio::select! {
                _=self.stop.changed()=>{stopped(ws).await;return Ok(())},
                _=tokio::time::sleep_until((last_ping+Duration::from_secs(9)).into())=>return Ok(()),
                result=async{match &mut self.rtc{Some(peer)=>peer.drive().await,None=>std::future::pending().await}}=>return result,
                packet=rx.recv()=>{
                    let Some(packet)=packet else{return Ok(())};
                    self.packet(ws,packet).await?;
                }
                msg=ws.recv()=>{
                    let msg=match msg {
                        Some(Ok(Message::Text(data)))=>data,
                        Some(Ok(Message::Ping(_)|Message::Pong(_)))=>continue,
                        _=>return Ok(()),
                    };
                    if let Some(id)=msg.strip_prefix("ping:").and_then(|s|s.parse::<u32>().ok()){
                        last_ping=Instant::now();
                        text(ws,format!("pong:{id}")).await?;
                    }else if let Some(seq)=msg.strip_prefix("ack:").and_then(|s|s.parse::<u32>().ok()){
                        self.flow.acknowledge(seq);
                    }else if let Some(body)=msg.strip_prefix("diag:"){
                        self.diagnostics(ws,body).await?;
                    }else if let Some(peer)=self.rtc.as_mut() {
                        if msg.starts_with("v=0"){peer.answer(&msg)?;}
                        else if msg=="resync" && resynced.is_none_or(|last|last.elapsed()>=Duration::from_secs(45)) {
                            self.offer(ws).await?;
                            resynced=Some(Instant::now());
                        }
                    }
                }
            }
        }
    }

    async fn packet(&mut self, ws: &mut WebSocket, packet: Packet) -> Result<()> {
        if let Some(levels) = packet.spectrum {
            self.server.control.status.lock().unwrap().levels = levels;
            if !self.flow.under_pressure() {
                let bars: String = levels.iter().map(|v| char::from(33 + *v)).collect();
                text(ws, format!("viz:{bars}")).await?;
            }
        }
        if let Some(peer) = self.rtc.as_mut() {
            return peer.write(packet);
        }
        let pc = packet
            .captured
            .saturating_duration_since(self.epoch)
            .as_millis() as u32;
        let dispatch = packet.captured.elapsed().as_millis() as u32;
        if let Some(header) = self.flow.header(pc, dispatch, packet.frames) {
            let mut data = Vec::with_capacity(24 + packet.data.len());
            for word in header {
                data.extend(word.to_le_bytes());
            }
            if self.video {
                data.extend(u32::MAX.to_le_bytes());
            }
            data.extend(packet.data);
            send(ws, Message::Binary(data.into())).await?;
        } else if self.flow.take_ack_request() {
            text(ws, "ack?").await?;
        }
        Ok(())
    }

    async fn diagnostics(&mut self, ws: &mut WebSocket, body: &str) -> Result<()> {
        match body {
            "on" => {
                self.sharing.get_or_insert_with(Instant::now);
                return Ok(());
            }
            "off" => {
                self.sharing = None;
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
        let line = serde_json::json!({
            "version":env!("CARGO_PKG_VERSION"),"codec":self.mode,"speaker_eq":self.eq,
            "sharing_ms":start.elapsed().as_millis(),
            "timestamp_ms":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),
            "report":report,
        });
        let ok = tokio::task::spawn_blocking(move || {
            crate::directory()
                .is_some_and(|dir| report::append(&dir, format!("{line}\n").as_bytes()).is_ok())
        })
        .await
        .unwrap_or(false);
        text(ws, if ok { "diag:saved" } else { "diag:failed" }).await
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
