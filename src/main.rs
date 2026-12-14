#[cfg(not(target_os = "linux"))]
compile_error!("AnySpeaker currently supports Linux only.");

mod brand;
mod connection;
mod flow;
mod indicator;
mod maintenance;
mod media;
mod network;
mod player;
mod protocol;
mod release;
mod report;
mod route;
mod session;
mod settings;
mod transport;
mod ui;
mod update;

use gtk::prelude::*;
use protocol::{APP_ID, TITLE, WS_PROTOCOL};
use session::{State, StopReason};
use soup::prelude::{ServerExt, ServerExtManual};
use std::{net::Ipv4Addr, process::Command, rc::Rc, time::Duration};

type Result<T> = std::result::Result<T, String>;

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
    let page = player::page(&glib::host_name());
    let visits = state.clone();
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
            ("application/wasm", player::OPUS)
        } else if route == license {
            ("text/plain; charset=utf-8", player::OPUS_LICENSE)
        } else {
            visits.borrow_mut().page_opened = true;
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
                    session::stop(&st, StopReason::Disconnect(ws))
                }
            });
            let weak = Rc::downgrade(&state);
            let check = native.clone();
            let high_priority = media_priority.is_active();
            ws.connect_message(move |ws, _, bytes| {
                if let (Some(st), Ok(text)) = (weak.upgrade(), std::str::from_utf8(bytes)) {
                    session::handle(&st, ws, text, check.is_active(), high_priority, local)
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
    let state = State::default();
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
    server.add_handler(Some(player::ICON_PATH), move |_, msg, route, _| {
        if route != player::ICON_PATH {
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
    let _indicator = ui::indicator(&window).map_err(|e| eprintln!("Tray icon unavailable: {e}"));
    for sig in [2, 15] {
        let st = state.clone();
        glib::unix_signal_add_local_once(sig, move || session::request_quit(&st));
    }
    let st = state.clone();
    glib::timeout_add_local(Duration::from_millis(50), move || session::poll(&st));
    gtk::main();
    ServerExt::disconnect(&server);
    let action = state.borrow_mut().after_quit.take();
    if let Some(warning) = state.borrow().warning.as_ref() {
        return Err(format!("Check your desktop audio output.\n{warning}"));
    }
    if let Some(action) = action {
        return action.run();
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

#[test]
fn lan_uses_a_private_ethernet_or_wifi_address() {
    let addresses =
        "1: lo inet 127.0.0.1/8\n2: tailscale0 inet 10.0.0.2/24\n3: eth0 inet 192.0.2.1/24";
    assert_eq!(lan(addresses), None);
    let wifi = format!("{addresses}\n4: wlan0 inet 192.168.1.10/24");
    assert_eq!(lan(&wifi), Some(Ipv4Addr::new(192, 168, 1, 10)));
}
