mod brand;
mod diagnostics;
mod flow;
mod indicator;
mod media;
mod network;
mod protocol;
mod report;
mod route;
mod ui;
use gtk::prelude::*;
use soup::{
    prelude::{ServerExt, ServerExtManual},
    WebsocketConnection as Socket, WebsocketState,
};
use std::{
    cell::RefCell,
    net::Ipv4Addr,
    process::Command,
    rc::Rc,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
#[cfg(test)]
use protocol::PAGE;
use protocol::{playback, APP_ID, TITLE, WS_PROTOCOL};
fn run(cmd: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("{cmd}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn lan(lines: &str) -> Option<Ipv4Addr> {
    lines
        .lines()
        .filter_map(|l| {
            let mut cols = l.split_whitespace();
            let name = cols.nth(1)?;
            if !["en", "eth", "wl"].iter().any(|p| name.starts_with(p)) {
                return None;
            }
            cols.nth(1)?.split('/').next()?.parse::<Ipv4Addr>().ok()
        })
        .find(Ipv4Addr::is_private)
}
enum Frame {
    Started,
    Levels([u8; 40]),
    Audio(media::Packet, Instant, u32),
    Offer(String),
}
struct Capture {
    local: std::net::SocketAddrV4,
    native: bool,
    video: bool,
    eq: bool,
    priority: bool,
    rtp: Option<Arc<network::RtpMonitor>>,
}
fn stream(
    mode: &str,
    capture: Capture,
    rx: mpsc::Receiver<String>,
    tx: &glib::SyncSender<Frame>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let route = route::Route::new(warnings, mode == "pcm24")?;
    let webrtc = capture.rtp.is_some();
    let source = route.capture(capture.native, capture.video || webrtc);
    let source = if capture.eq {
        media::speaker_eq(&source)
    } else {
        source
    };
    let mut p = media::Pipeline::on_lan(&source, mode, capture.video, capture.local)?;
    tx.send(Frame::Started).map_err(|_| "Disconnected")?;
    if let Some(monitor) = capture.rtp {
        let mut last_sync: Option<Instant> = None;
        loop {
            if !connect_webrtc(&p, &rx, tx)? {
                return Ok(());
            }
            p.monitor_rtp(monitor.clone(), capture.priority);
            loop {
                match rx.recv_timeout(Duration::from_millis(40)) {
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Ok(command)
                        if command == "resync"
                            && last_sync.is_none_or(|t| t.elapsed() >= Duration::from_secs(45)) =>
                    {
                        break
                    }
                    _ => send_spectrum(&p, tx)?,
                }
            }
            // Rebuild the media peer only. The listener, private socket, Stop
            // controls and audio route stay in place until the session ends.
            last_sync = Some(Instant::now());
            drop(p);
            monitor.resync();
            p = media::Pipeline::on_lan(&source, mode, false, capture.local)?;
        }
    }
    let mut last = Instant::now();
    while rx.try_recv() != Err(mpsc::TryRecvError::Disconnected) {
        if let Some(packet) = p.packet()? {
            last = Instant::now();
            let count = media::sample_frames(mode, &packet.data)?;
            if tx.send(Frame::Audio(packet, last, count)).is_err() {
                return Ok(());
            }
            // Never put a spectrum update ahead of the packet it describes.
            send_spectrum(&p, tx)?;
        } else if last.elapsed() > Duration::from_secs(5) {
            return Err("No audio packets. Try the alternate capture setting.".into());
        }
    }
    Ok(())
}

fn send_spectrum(p: &media::Pipeline, tx: &glib::SyncSender<Frame>) -> Result<()> {
    if let Some(values) = p.check()? {
        let _ = tx.try_send(Frame::Levels(values));
    }
    Ok(())
}

fn connect_webrtc(
    p: &media::Pipeline,
    rx: &mpsc::Receiver<String>,
    tx: &glib::SyncSender<Frame>,
) -> Result<bool> {
    let start = Instant::now();
    let mut ready = false;
    let mut sent = false;
    while start.elapsed() < Duration::from_secs(10) {
        send_spectrum(p, tx)?;
        if !ready {
            ready = p.begin_offer()?;
        }
        if ready && !sent {
            if let Some(offer) = p.offer() {
                tx.send(Frame::Offer(offer)).map_err(|_| "Disconnected")?;
                sent = true;
            }
        }
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(msg) if sent && msg.starts_with("v=0") => {
                p.answer(&msg)?;
                return Ok(true);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
            _ => (),
        }
    }
    Err("WebRTC timed out. Select Adaptive.".into())
}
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
struct Session {
    log: diagnostics::Log,
    active: Option<Active>,
    quitting: bool,
    stopped_by_pc: bool,
    warning: Option<String>,
}
type State = Rc<RefCell<Session>>;

enum StopReason<'a> {
    Desktop,
    Disconnect(&'a Socket),
    Timeout,
}

// Keep the slot reserved until the worker has restored the previous route.
// Closing a socket may synchronously call back into stop().
fn stop(state: &State, reason: StopReason<'_>) {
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

fn request_quit(state: &State) {
    state.borrow_mut().quitting = true;
    stop(state, StopReason::Desktop);
}

fn poll_session(state: &State) -> glib::ControlFlow {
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

fn handle(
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
        .filter(|m| playback(m).is_some())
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
    let Some((msg, video, eq)) = playback(msg) else {
        return;
    };
    let mode = msg.to_owned();
    let (sender, rx) = mpsc::sync_channel(1);
    #[allow(deprecated)]
    let (tx, frames) =
        glib::MainContext::sync_channel(glib::Priority::DEFAULT, if video { 8 } else { 40 });
    let rtp = media::opus_bitrate(msg).map(|_| Arc::new(network::RtpMonitor::default()));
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
        let result = stream(&mode, capture, rx, &tx, &mut warnings);
        (result, warnings)
    });
    state.borrow_mut().warning = None;
    state.borrow_mut().stopped_by_pc = false;
    state.borrow_mut().active = Some(Active {
        indicator: None,
        levels: [0; 40],
        new_levels: false,
        rtp,
        network: if media::adaptive(msg) {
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
                let pc = captured.saturating_duration_since(epoch).as_millis() as u32;
                let dispatch = captured.elapsed().as_millis().min(u32::MAX as u128) as u32;
                let (header, request_ack) = {
                    let mut session = st.borrow_mut();
                    let Some(a) = session.active.as_mut() else {
                        return glib::ControlFlow::Break;
                    };
                    let header = a.flow.header(pc, dispatch, count);
                    let request = a.flow.take_ack_request();
                    if request {
                        a.network.request_ack();
                    }
                    (header, request)
                };
                let Some(header) = header else {
                    // One explicit request per stall, even if iOS has suspended timers.
                    if request_ack {
                        socket.send_text("ack?");
                    }
                    return glib::ControlFlow::Continue;
                };
                stamp.clear();
                for field in header {
                    stamp.extend_from_slice(&field.to_le_bytes());
                }
                if video {
                    stamp.extend_from_slice(&packet.age_ms.unwrap_or(u32::MAX).to_le_bytes());
                }
                stamp.extend_from_slice(&packet.data);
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
fn serve(
    origin: &str,
    local: std::net::SocketAddrV4,
    path: &str,
    state: State,
    native: gtk::CheckButton,
    priority: gtk::CheckButton,
) -> soup::Server {
    let server: soup::Server = glib::Object::new();
    let root = path.to_string();
    let decoder = format!("{path}opus.wasm");
    let license = format!("{path}opus-LICENSE.txt");
    let page = protocol::page();
    server.add_handler(Some(path), move |_, msg, route, _| {
        if route != root && route != decoder && route != license {
            msg.set_status(404, None);
            return;
        }
        if let Some(headers) = msg.response_headers() {
            headers.append("Cache-Control", "no-store");
            headers.append("Referrer-Policy", "no-referrer")
        }
        msg.set_status(200, None);
        let (mime, data): (_, &[u8]) = if route == decoder {
            ("application/wasm", include_bytes!("../assets/opus.wasm"))
        } else if route == license {
            (
                "text/plain; charset=utf-8",
                include_bytes!("../assets/opus-LICENSE.txt"),
            )
        } else {
            ("text/html; charset=utf-8", page.as_bytes())
        };
        msg.set_response(Some(mime), soup::MemoryUse::Copy, data)
    });
    let endpoint = format!("{}-stream", path.trim_end_matches('/'));
    // Only affect the private WebSocket, never other processes or system QoS.
    let stream_path = endpoint.clone();
    let media_priority = priority.clone();
    server.connect_request_read(move |_, message| {
        if !message
            .uri()
            .is_some_and(|u| u.path().as_str() == stream_path)
        {
            return;
        }
        if let Some(sock) = message.socket() {
            let _ = sock.set_option(libc::IPPROTO_TCP, libc::TCP_NODELAY, 1);
            if priority.is_active() {
                // CS4 is DSCP 32, shifted past the two ECN bits.
                if let Err(e) = sock.set_option(libc::IPPROTO_IP, libc::IP_TOS, 32 << 2) {
                    eprintln!("Could not set CS4: {e}");
                    priority.set_active(false);
                    priority.set_label("Wi-Fi priority unavailable");
                }
            }
        }
    });
    let expected = endpoint.clone();
    let allowed = origin.to_owned();
    server.add_websocket_handler(
        Some(&endpoint),
        Some(origin),
        &[WS_PROTOCOL],
        move |_, _, route, ws| {
            if route != expected
                || ws.origin().as_deref() != Some(allowed.as_str())
                || ws.protocol().as_deref() != Some(WS_PROTOCOL)
            {
                ws.close(1008, None);
                return;
            }
            ws.set_max_incoming_payload_size(65536);
            let weak = Rc::downgrade(&state);
            ws.connect_closed(move |ws| {
                if let Some(st) = weak.upgrade() {
                    stop(&st, StopReason::Disconnect(ws))
                }
            });
            let weak = Rc::downgrade(&state);
            let check = native.clone();
            let high_priority = media_priority.is_active();
            ws.connect_message(move |ws, _, bytes| {
                if let (Some(st), Ok(text)) = (weak.upgrade(), std::str::from_utf8(bytes)) {
                    handle(&st, ws, text, check.is_active(), high_priority, local)
                }
            });
            // Retain the upgraded connection until the browser sends its first message.
            let keep = ws.clone();
            glib::timeout_add_local_once(Duration::from_secs(6), move || drop(keep));
        },
    );
    server
}
fn start() -> Result<()> {
    if let Some(dir) = std::env::args_os()
        .nth(1)
        .filter(|arg| arg == "--install-icons")
        .and_then(|_| std::env::args_os().nth(2))
    {
        return brand::install(std::path::Path::new(&dir));
    }
    glib::set_prgname(Some(APP_ID));
    glib::set_application_name(TITLE);
    gtk::init().map_err(|e| e.to_string())?;
    let ip = lan(&run(
        "ip",
        &["-o", "-4", "addr", "show", "up", "scope", "global"],
    )?)
    .ok_or("Connect to your local Wi-Fi or Ethernet first.")?;
    let token =
        std::fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|e| e.to_string())?;
    let path = format!("/{}/", token.trim());
    let local = std::net::SocketAddrV4::new(ip, protocol::PORT);
    let origin = format!("http://{local}");
    let url = format!("{origin}{path}?v=3");
    let state: State = Rc::default();
    let native = ui::direct_capture_option();
    let priority = ui::wifi_priority_option();
    let server = serve(
        &origin,
        local,
        &path,
        state.clone(),
        native.clone(),
        priority.clone(),
    );
    let logo = brand::png(180)?;
    server.add_handler(Some(brand::URL), move |_, msg, route, _| {
        if route != brand::URL {
            msg.set_status(404, None);
            return;
        }
        msg.set_status(200, None);
        msg.set_response(Some("image/png"), soup::MemoryUse::Copy, &logo);
    });
    let addr = gio::InetSocketAddress::new(
        &gio::InetAddress::from_string(&ip.to_string()).unwrap(),
        local.port(),
    );
    server
        .listen(&addr, soup::ServerListenOptions::empty())
        .map_err(|e| format!("{e}. Close the other audio shortcut first."))?;
    let qr = Command::new("qrencode")
        .args(["-s", "4", "-o", "-", &url])
        .output()
        .map_err(|e| e.to_string())?;
    let data = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(qr.stdout));
    let pix = gtk::gdk_pixbuf::Pixbuf::from_stream(&data, None::<&gio::Cancellable>)
        .map_err(|e| e.to_string())?;
    let window = ui::build(&url, &pix, &native, &priority, state.clone())?;
    window.show_all();
    for sig in [2, 15] {
        let st = state.clone();
        glib::unix_signal_add_local_once(sig, move || request_quit(&st));
    }
    let st = state.clone();
    glib::timeout_add_local(Duration::from_millis(50), move || poll_session(&st));
    gtk::main();
    ServerExt::disconnect(&server);
    if let Some(warning) = state.borrow().warning.as_ref() {
        return Err(format!("Check your desktop audio output.\n{warning}"));
    }
    Ok(())
}
fn main() {
    if let Err(e) = start() {
        eprintln!("{e}");
        let _ = run(
            "zenity",
            &["--error", "--no-markup", "--title", TITLE, "--text", &e],
        );
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wifi() {
        assert_eq!(lan("1: lo inet 127.0.0.1/8\n2: tailscale0 inet 100.0.0.1/32\n3: wlan0 inet 192.168.1.10/24").unwrap().to_string(),"192.168.1.10")
    }
    #[test]
    fn playback_settings() {
        assert_eq!(playback("eq:video:music"), Some(("music", true, true)));
        assert_eq!(playback("eq:rtc256"), Some(("rtc256", false, true)));
        assert_eq!(playback("video:ima"), Some(("ima", true, false)));
        for bad in [
            "eq:diag:on",
            "video:rtc",
            "eq:eq:pcm",
            "resume:music",
            "video:",
        ] {
            assert!(playback(bad).is_none());
        }
    }
    #[test]
    fn packets() {
        for (mode, video) in [
            ("music", true),
            ("ima", true),
            ("ima", false),
            ("pcm", false),
            ("pcm24", false),
            ("flac", false),
        ] {
            let p = media::Pipeline::new(
                "audiotestsrc is-live=true samplesperbuffer=480",
                mode,
                video,
            )
            .unwrap();
            let mut total = 0;
            for _ in 0..25 {
                let Some(b) = p.packet().unwrap() else {
                    continue;
                };
                let frames = media::sample_frames(mode, &b.data).unwrap();
                assert_eq!(
                    frames,
                    match mode {
                        "ima" if video => 505,
                        "ima" => 1017,
                        "flac" => 1024,
                        _ => 480,
                    }
                );
                assert!(b.data.iter().any(|&v| v != 0));
                if video {
                    assert!(b.age_ms.is_some());
                }
                total += b.data.len()
            }
            assert!(total > 0);
            println!("{mode}: {total} bytes");
        }
    }
    #[test]
    fn rtc() {
        let p = media::Pipeline::new("audiotestsrc is-live=true", "rtc", false).unwrap();
        let rtp = Arc::new(network::RtpMonitor::default());
        rtp.sharing(true);
        p.monitor_rtp(rtp.clone(), false);
        for _ in 0..100 {
            if p.begin_offer().unwrap() {
                // The live source keeps producing frames during negotiation.
                // None should be queued to send before there's a receiver.
                thread::sleep(Duration::from_millis(80));
                assert_eq!(rtp.take_report().unwrap().packets, 0);
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("No offer")
    }
    #[test]
    fn spectrum() {
        for (wave, loud) in [("sine", true), ("silence", false)] {
            let p = media::Pipeline::new(
                &format!("audiotestsrc is-live=true wave={wave} freq=440"),
                "ima",
                false,
            )
            .unwrap();
            let mut seen = false;
            for _ in 0..28 {
                p.packet().unwrap();
                if let Some(levels) = p.check().unwrap() {
                    seen = true;
                    assert_eq!(levels.iter().any(|x| *x > 35), loud);
                    if loud {
                        assert!(levels[8] > 30 || levels[9] > 30)
                    }
                }
            }
            assert!(seen);
        }
    }
    #[test]
    fn invalid_input() {
        assert!(media::Pipeline::new("notavalidsource", "ima", false).is_err());
        assert!(media::Pipeline::new("audiotestsrc", "invalid", false).is_err());
        assert!(media::Pipeline::new("audiotestsrc", "rtc999", false).is_err());
        assert!(media::sample_frames("pcm24", &[0; 4]).is_err());
        assert!(media::sample_frames("flac", b"fLaC").is_err());
    }
}

#[cfg(test)]
mod session_test;
