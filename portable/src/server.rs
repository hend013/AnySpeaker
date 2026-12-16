//! Portable app control, LAN selection, HTTP routes and WebSocket upgrades.
mod session;
#[cfg(test)]
mod tests;

use crate::{
    appearance, capture,
    mixer::{Channel, Level, Recovery},
    network::Connection,
    palette::DEFAULT_ACCENT,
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
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
};
use tokio::{net::TcpListener, sync::watch};

#[derive(Clone)]
pub struct Status {
    pub playing: Option<String>,
    pub paired: usize,
    pub streaming: usize,
    pub connecting: usize,
    pub devices: Vec<Device>,
    pub error: Option<String>,
    pub levels: [u8; 40],
    pub preferences: Preferences,
    pub tcp: Option<Snapshot>,
    pub priority_active: bool,
    pub page_opened: bool,
}

#[derive(Clone)]
pub struct Device {
    pub number: u64,
    pub label: String,
    pub remote: IpAddr,
    pub streaming: bool,
}

// A page keeps its pairing socket open independently of the audio socket.
// A legacy one-socket device only keeps its channel during playback.
#[derive(Default)]
struct Sessions {
    pairs: HashMap<String, Pair>,
    recovery: Recovery,
    sharing: crate::now::Sharing,
    number: u64,
    listeners: Vec<Listener>,
    // Includes holds winding down on the recorder's blocking thread.
    holds: usize,
    preferences: Preferences,
    page_opened: bool,
    error: Option<String>,
    legacy_stopped: bool,
    quitting: bool,
}

struct Pair {
    stopped: bool,
    handoff: Option<tokio::sync::oneshot::Sender<()>>,
    remote: IpAddr,
    disconnect: watch::Sender<()>,
    channel: Channel,
    now: crate::now::Subscription,
}

struct Listener {
    id: String,
    mode: String,
    legacy: bool,
    closing: bool,
    connecting: bool,
    has_audio: bool,
    superseded: bool,
    levels: [u8; 40],
    tcp: Option<Snapshot>,
    priority_active: bool,
}

impl Sessions {
    fn streaming(&self, id: &str) -> bool {
        self.listeners
            .iter()
            .any(|l| l.id == id && !l.closing && !l.connecting)
    }

    fn refresh_sharing(&mut self) {
        let requested = self
            .pairs
            .iter()
            .any(|(id, p)| p.now.requested && self.streaming(id));
        self.sharing.refresh(requested);
    }

    fn now_message(&mut self, id: &str) -> Option<String> {
        let playing = self.streaming(id);
        self.pairs.get_mut(id)?.now.next(&self.sharing, playing)
    }

    fn add_device(&mut self, id: String, remote: IpAddr) -> watch::Receiver<()> {
        self.number += 1;
        let (disconnect, receiver) = watch::channel(());
        self.pairs.insert(
            id,
            Pair {
                channel: Channel::new(self.number),
                now: Default::default(),
                stopped: false,
                handoff: None,
                remote,
                disconnect,
            },
        );
        receiver
    }

    fn pair(
        &mut self,
        id: String,
        remote: IpAddr,
        ticket: Option<&str>,
    ) -> std::result::Result<watch::Receiver<()>, &'static str> {
        if let Some(key) = ticket {
            if let Some(pair) = self
                .pairs
                .values()
                .find(|p| p.channel.reconnect.as_deref() == Some(key))
            {
                return Err(if pair.stopped {
                    protocol::LOST_PAIR
                } else {
                    protocol::PAIR_BUSY
                });
            }
        }
        if self.quitting || self.devices() >= protocol::MAX_DEVICES {
            // An expired control socket can still be winding down its audio.
            return Err(
                if ticket.is_some() && self.pairs.len() < protocol::MAX_DEVICES {
                    protocol::PAIR_BUSY
                } else {
                    protocol::FULL
                },
            );
        }
        let disconnect = self.add_device(id.clone(), remote);
        if let Some(key) = ticket {
            if !self
                .recovery
                .redeem(key, &mut self.pairs.get_mut(&id).unwrap().channel)
            {
                self.pairs.remove(&id);
                return Err(protocol::LOST_PAIR);
            }
        }
        Ok(disconnect)
    }

    fn pairing_lost(&mut self, id: &str) -> bool {
        let Some(pair) = self.unpair(id) else {
            return false;
        };
        if !pair.stopped {
            self.recovery.remember(&pair.channel);
        }
        true
    }

    // Only the stream task removes its own registration, after its worker exits.
    fn listener(&mut self, id: &str) -> &mut Listener {
        self.listeners
            .iter_mut()
            .find(|l| l.id == id)
            .expect("registered stream")
    }

    fn begin_capture(&mut self, id: &str) -> bool {
        let listener = self.listener(id);
        if listener.closing {
            return false;
        }
        if listener.connecting {
            listener.connecting = false;
            self.refresh_sharing();
        }
        true
    }

    fn unpair(&mut self, id: &str) -> Option<Pair> {
        let pair = self.pairs.remove(id)?;
        if let Some(listener) = self.listeners.iter_mut().find(|l| l.id == id) {
            listener.closing = true;
            // Legacy resumes have no token. After removing a one-socket
            // device, wait for a manual legacy Play, as with desktop Stop.
            self.legacy_stopped |= listener.legacy;
        }
        self.refresh_sharing();
        Some(pair)
    }

    fn devices(&self) -> usize {
        // Hold a slot for a disconnected device until its capture worker exits.
        self.pairs.len()
            + self
                .listeners
                .iter()
                .filter(|l| !self.pairs.contains_key(&l.id))
                .count()
    }

    fn register(
        &mut self,
        token: Option<&str>,
        mode: &str,
        resume: bool,
        initial: u8,
        remote: IpAddr,
    ) -> std::result::Result<(String, Level, watch::Receiver<()>), &'static str> {
        if self.quitting {
            return Err("stopped");
        }
        if let Some(id) = token {
            let device = self.pairs.get_mut(id).ok_or(protocol::LOST_PAIR)?;
            if resume && device.stopped {
                return Err("stopped");
            }
            // A manual start authorises this page's subsequent retries
            // even when its previous worker is still restoring the route.
            device.stopped = false;
            if let Some(existing) = self.listeners.iter().find(|l| l.id == id) {
                return Err(if existing.closing {
                    "Error: Restoring PC audio."
                } else {
                    protocol::PAIR_BUSY
                });
            }
        } else if resume && self.legacy_stopped {
            return Err("stopped");
        } else if self.devices() >= protocol::MAX_DEVICES {
            return Err(protocol::FULL);
        } else {
            self.legacy_stopped = false;
        }
        if !self.listeners.is_empty() && self.listeners.iter().all(|l| l.closing) {
            return Err("Error: Restoring PC audio.");
        }
        let id = token.map_or_else(protocol::pair_token, str::to_owned);
        if token.is_none() {
            self.add_device(id.clone(), remote);
        }
        let pair = self.pairs.get_mut(&id).unwrap();
        pair.now.restart();
        let gain = pair.channel.start(initial);
        let disconnect = pair.disconnect.subscribe();
        self.listeners.push(Listener {
            id: id.clone(),
            mode: mode.into(),
            legacy: token.is_none(),
            closing: false,
            connecting: protocol::opus_bitrate(mode).is_some(),
            has_audio: false,
            superseded: false,
            levels: [0; 40],
            tcp: None,
            priority_active: false,
        });
        self.refresh_sharing();
        self.error = None;
        Ok((id, gain, disconnect))
    }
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

// Keep the window-system fallback separate from explicit desktop settings.
// The tray can update the latter even while the window is minimised.
#[derive(Default)]
struct Appearance {
    preferences: appearance::Preferences,
    system_dark: bool,
}

#[derive(Clone)]
pub struct Control {
    sessions: Arc<Mutex<Sessions>>,
    appearance: watch::Sender<Appearance>,
    stop: watch::Sender<u64>,
    after_quit: Arc<Mutex<Option<crate::maintenance::Action>>>,
}

impl Control {
    pub fn new() -> Self {
        Self {
            sessions: Arc::default(),
            appearance: watch::channel(Appearance::default()).0,
            stop: watch::channel(0).0,
            after_quit: Arc::default(),
        }
    }
    pub fn sharing_enabled(&self) -> bool {
        self.sessions.lock().unwrap().sharing.enabled()
    }
    pub fn share_now_playing(&self, enabled: bool) {
        let mut state = self.sessions.lock().unwrap();
        state.sharing.set_enabled(enabled);
        state.refresh_sharing();
    }
    pub fn appearance(&self) -> appearance::Preferences {
        self.appearance.borrow().preferences
    }
    pub fn set_appearance(&self, preferences: appearance::Preferences) {
        self.appearance.send_if_modified(|old| {
            std::mem::replace(&mut old.preferences, preferences) != preferences
        });
    }
    pub fn set_system_dark(&self, dark: bool) {
        self.appearance
            .send_if_modified(|old| std::mem::replace(&mut old.system_dark, dark) != dark);
    }
    pub fn browser_theme(&self) -> player::Theme {
        let desktop = self.appearance.borrow();
        player::Theme {
            dark: desktop.preferences.dark.unwrap_or(desktop.system_dark),
            accent: desktop.preferences.accent.unwrap_or(DEFAULT_ACCENT),
        }
    }
    pub fn snapshot(&self) -> Status {
        let state = self.sessions.lock().unwrap();
        let live = state.listeners.iter().filter(|l| !l.closing);
        let active = live.clone().filter(|l| !l.connecting);
        // A cancelled negotiation never took the route and has nothing to restore.
        let first = active
            .clone()
            .next()
            .or_else(|| live.clone().next())
            .or_else(|| state.listeners.iter().find(|l| !l.connecting));
        let switching = state
            .pairs
            .iter()
            .filter(|(id, pair)| pair.handoff.is_some() && !live.clone().any(|l| &l.id == *id))
            .count();
        let mut levels = [0; 40];
        for listener in active.clone() {
            for (current, level) in levels.iter_mut().zip(listener.levels) {
                *current = level.max(*current);
            }
        }
        // Keep the list in pairing order even when devices have matching names.
        let mut devices: Vec<_> = state
            .pairs
            .iter()
            .map(|(id, pair)| Device {
                number: pair.channel.number,
                label: pair.channel.label(),
                remote: pair.remote,
                streaming: active.clone().any(|listener| &listener.id == id),
            })
            .collect();
        devices.sort_unstable_by_key(|device| device.number);
        Status {
            playing: first
                .map(|l| l.mode.clone())
                .or_else(|| (state.holds != 0).then(|| "switching".into())),
            paired: devices.len(),
            streaming: active.count(),
            connecting: live.filter(|l| l.connecting).count() + switching,
            devices,
            error: state.error.clone(),
            levels,
            preferences: state.preferences,
            tcp: first.and_then(|l| l.tcp),
            priority_active: first.is_some_and(|l| l.priority_active),
            page_opened: state.page_opened,
        }
    }
    pub fn configure(&self, preferences: Preferences) -> bool {
        let mut state = self.sessions.lock().unwrap();
        if !state.listeners.is_empty() || state.holds != 0 || state.quitting {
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
        let mut state = self.sessions.lock().unwrap();
        state.quitting |= exit;
        state.legacy_stopped = true;
        state.recovery = Recovery::default();
        for pair in state.pairs.values_mut() {
            pair.stopped = true;
            pair.handoff = None;
        }
        for listener in &mut state.listeners {
            listener.closing = true;
        }
        state.refresh_sharing();
        self.stop.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub fn disconnect(&self, number: u64) {
        let mut state = self.sessions.lock().unwrap();
        // A stale click must never affect a new page with the same name or IP.
        let Some(id) = state
            .pairs
            .iter()
            .find_map(|(id, pair)| (pair.channel.number == number).then(|| id.clone()))
        else {
            return;
        };
        let pair = state.unpair(&id).unwrap();
        // Revoke the token before notifying both sockets. Dropping the sender
        // without sending instead signals a naturally expired pairing.
        let _ = pair.disconnect.send(());
    }
    pub fn error(&self, text: String) {
        self.sessions.lock().unwrap().error = Some(text);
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
    engine: Arc<capture::Engine>,
    capture: capture::Recorder,
}

pub async fn start(ip: Ipv4Addr, control: Control) -> Result<String> {
    if !ip.is_private() {
        return Err("A private network address is required".into());
    }
    let listener = TcpListener::bind((ip, protocol::PORT))
        .await
        .map_err(|e| format!("Cannot open port 8090. Close any other copy of AnySpeaker. {e}"))?;
    launch(listener, control, capture::run, player_page)
}

fn player_page(theme: player::Theme) -> String {
    player::themed_page(&gethostname::gethostname().to_string_lossy(), theme)
}

fn launch(
    listener: TcpListener,
    control: Control,
    capture: capture::Recorder,
    page: impl Fn(player::Theme) -> String + Clone + Send + Sync + 'static,
) -> Result<String> {
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    let path = format!("/{}", uuid::Uuid::new_v4().simple());
    let (origin, link) = crate::connection::pairing_link(local, &path);
    let server = Server {
        control: control.clone(),
        origin,
        engine: Arc::default(),
        local,
        capture,
    };
    let visits = control.clone();
    let app = Router::new()
        .route(
            &format!("{path}/"),
            get(move || async move {
                visits.sessions.lock().unwrap().page_opened = true;
                asset("text/html; charset=utf-8", page(visits.browser_theme()))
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
