//! Portable app control, LAN selection, HTTP routes and WebSocket upgrades.
mod session;
#[cfg(test)]
mod tests;

use crate::{
    audio::Pipeline,
    capture,
    network::Connection,
    player,
    protocol::{self, WS_PROTOCOL},
    transport::Snapshot,
    Result,
};
use axum::{
    extract::{ws::WebSocketUpgrade, ConnectInfo, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{atomic::AtomicBool, Arc, Mutex},
};
use tokio::{net::TcpListener, sync::watch};

#[derive(Clone)]
pub struct Status {
    pub playing: Option<String>,
    pub error: Option<String>,
    pub levels: [u8; 40],
    pub preferences: Preferences,
    pub tcp: Option<Snapshot>,
    pub priority_active: bool,
    pub page_opened: bool,
    stopped: bool,
    restoring: bool,
    quitting: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Preferences {
    pub priority: bool,
    pub capture: capture::Options,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            priority: true,
            capture: capture::Options::default(),
        }
    }
}

#[derive(Clone)]
pub struct Control {
    status: Arc<Mutex<Status>>,
    stop: watch::Sender<u64>,
    after_quit: Arc<Mutex<Option<crate::maintenance::Action>>>,
}

impl Control {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(Status {
                playing: None,
                error: None,
                levels: [0; 40],
                preferences: Preferences::default(),
                tcp: None,
                priority_active: false,
                page_opened: false,
                stopped: false,
                restoring: false,
                quitting: false,
            })),
            stop: watch::channel(0).0,
            after_quit: Arc::default(),
        }
    }
    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    pub fn configure(&self, preferences: Preferences) -> bool {
        let mut state = self.status.lock().unwrap();
        if state.playing.is_some() || state.restoring || state.quitting {
            return false;
        }
        state.preferences = preferences;
        true
    }
    pub fn schedule(&self, action: crate::maintenance::Action) {
        *self.after_quit.lock().unwrap() = Some(action);
        self.stop(true);
    }
    pub fn take_action(&self) -> Option<crate::maintenance::Action> {
        self.after_quit.lock().unwrap().take()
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
    capture: fn(Pipeline, &AtomicBool, capture::Options) -> Result<()>,
}

pub async fn start(ip: Ipv4Addr, control: Control) -> Result<String> {
    if !ip.is_private() {
        return Err("A private network address is required".into());
    }
    let listener = TcpListener::bind((ip, protocol::PORT))
        .await
        .map_err(|e| format!("Cannot open port 8090. Close any other copy of AnySpeaker. {e}"))?;
    launch(listener, control, capture::run, player_page())
}

fn player_page() -> String {
    player::page(&gethostname::gethostname().to_string_lossy())
}

fn launch(
    listener: TcpListener,
    control: Control,
    capture: fn(Pipeline, &AtomicBool, capture::Options) -> Result<()>,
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
    let visits = control.clone();
    let app = Router::new()
        .route(
            &format!("{path}/"),
            get(move || async move {
                visits.status.lock().unwrap().page_opened = true;
                asset("text/html; charset=utf-8", page)
            }),
        )
        .route(
            player::ICON_PATH,
            get(|| async { asset("image/png", player::ICON) }),
        )
        .route(
            &format!("{path}/opus.wasm"),
            get(|| async { asset("application/wasm", player::OPUS) }),
        )
        .route(
            &format!("{path}/opus-LICENSE.txt"),
            get(|| async { asset("text/plain; charset=utf-8", player::OPUS_LICENSE) }),
        )
        .route(&format!("{path}-stream"), get(upgrade))
        .with_state(server);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<Connection>(),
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
    ConnectInfo(connection): ConnectInfo<Connection>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let ws = ws
        .protocols([WS_PROTOCOL])
        .max_message_size(65536)
        .max_frame_size(65536);
    if headers.get(header::ORIGIN).and_then(|x| x.to_str().ok()) != Some(server.origin.as_str())
        || ws.selected_protocol().is_none()
        || !matches!(connection.remote.ip(),IpAddr::V4(ip) if ip.is_private() || (ip.is_loopback() && server.local.ip().is_loopback()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.on_upgrade(move |socket| session::run(server, socket, connection))
}
