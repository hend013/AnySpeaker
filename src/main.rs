#[cfg(not(target_os = "linux"))]
compile_error!("AnySpeaker currently supports Linux only.");

mod appearance;
mod artwork;
mod brand;
#[cfg(test)]
mod browser_tests;
mod connection;
mod controls;
mod cover;
mod firewall;
mod firewalld;
mod flow;
mod indicator;
mod lan_scope;
mod maintenance;
mod media;
mod mixer;
mod network;
mod now;
mod palette;
mod player;
mod protocol;
mod release;
mod remote;
mod report;
mod route;
mod rtc;
mod runtime;
mod session;
mod settings;
mod shortcuts;
mod theme;
mod transport;
mod ufw;
mod ui;
mod update;
mod volume;

use gtk::prelude::*;
use protocol::{APP_ID, TITLE, WS_PROTOCOL};
use session::{State, StopReason};
use soup::prelude::{ServerExt, ServerExtManual};
use std::{
    net::{IpAddr, Ipv4Addr},
    rc::Rc,
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

const FLATPAK_ID: &str = "io.github.hend013.AnySpeaker";

fn is_flatpak() -> bool {
    std::env::var("FLATPAK_ID").as_deref() == Ok(FLATPAK_ID)
}

#[cfg(test)]
fn run(cmd: &str, args: &[&str]) -> Result<String> {
    let out = std::process::Command::new(cmd)
        .args(args)
        .output()
        .map_err(|e| format!("{cmd}: {e}"))?;
    if !out.status.success() {
        return Err(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn lan(interfaces: &[if_addrs::Interface]) -> Option<Ipv4Addr> {
    interfaces.iter().find_map(|iface| {
        let IpAddr::V4(ip) = iface.ip() else {
            return None;
        };
        let ethernet_or_wifi = ["en", "eth", "wl"]
            .iter()
            .any(|p| iface.name.starts_with(p));
        (ethernet_or_wifi && iface.is_oper_up() && !iface.is_p2p() && ip.is_private()).then_some(ip)
    })
}

fn serve(
    origin: &str,
    local: std::net::SocketAddrV4,
    path: &str,
    state: State,
    native: gtk::CheckButton,
    priority: gtk::CheckButton,
) -> soup::Server {
    serve_page(origin, local, path, state, native, priority, |accent| {
        player::themed_page(&glib::host_name(), accent)
    })
}

fn serve_page(
    origin: &str,
    local: std::net::SocketAddrV4,
    path: &str,
    state: State,
    native: gtk::CheckButton,
    priority: gtk::CheckButton,
    page: impl Fn(palette::Rgb) -> String + 'static,
) -> soup::Server {
    let server: soup::Server = glib::Object::new();
    // The same icon also fills the phone's lock screen when a cover is missing.
    server.add_handler(Some(player::ICON_PATH), |_, msg, route, _| {
        if route != player::ICON_PATH {
            msg.set_status(404, None);
            return;
        }
        msg.set_status(200, None);
        msg.set_response(Some("image/png"), soup::MemoryUse::Copy, player::ICON);
    });
    let root = path.to_string();
    let decoder = format!("{path}opus.wasm");
    let license = format!("{path}opus-LICENSE.txt");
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
        let rendered;
        let (mime, data): (_, &[u8]) = if route == decoder {
            ("application/wasm", player::OPUS)
        } else if route == license {
            ("text/plain; charset=utf-8", player::OPUS_LICENSE)
        } else {
            let mut session = visits.borrow_mut();
            session.page_opened = true;
            rendered = page(session.accent());
            ("text/html; charset=utf-8", rendered.as_bytes())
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
        move |_, message, route, ws| {
            let remote = message
                .remote_address()
                .and_downcast::<gio::InetSocketAddress>()
                .and_then(|address| address.address().to_string().parse::<IpAddr>().ok());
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
                    session::handle(
                        &st,
                        ws,
                        text,
                        check.is_active(),
                        high_priority,
                        local,
                        remote,
                    )
                }
            });
            // Retain the upgraded connection until the browser sends its first message.
            let keep = ws.clone();
            glib::timeout_add_local_once(Duration::from_secs(6), move || drop(keep));
        },
    );
    server
}

// A second launcher click should leave the private link and audio route alone.
// The session bus is optional, including for standalone ZIP launches.
fn activate_running_window(token: Option<&str>) -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let call = |method: &str, args: glib::Variant| {
        bus.call_sync(
            Some(indicator::NAME),
            indicator::PATH,
            indicator::ITEM,
            method,
            Some(&args),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            2000,
            gio::Cancellable::NONE,
        )
    };
    if let Some(token) = token {
        // Older instances may only support Activate.
        let _ = call("ProvideXdgActivationToken", (token,).to_variant());
    }
    call("Activate", (0i32, 0i32).to_variant()).is_ok()
}

// No session timer is needed until a page pairs or starts streaming. A
// queued wake also handles quitting while the pairing screen is idle.
fn monitor_session(state: &State) -> glib::JoinHandle<()> {
    let (tx, mut updates) = tokio::sync::mpsc::channel(1);
    let refresh = state.borrow_mut().wake.take();
    state.borrow_mut().wake = Some(Rc::new(move || {
        if let Some(refresh) = &refresh {
            refresh();
        }
        let _ = tx.try_send(());
    }));
    let state = state.clone();
    glib::MainContext::default().spawn_local(async move {
        loop {
            let interval = {
                let session = state.borrow();
                if !session.needs_poll() {
                    None
                } else if matches!(session.status(), "idle" | "warning") {
                    Some(Duration::from_millis(250))
                } else {
                    Some(Duration::from_millis(50))
                }
            };
            tokio::select! {
                event = updates.recv() => if event.is_none() { break; },
                _ = glib::timeout_future(interval.unwrap_or_default()), if interval.is_some() => {},
            }
            if session::poll(&state) == glib::ControlFlow::Break {
                break;
            }
        }
    })
}

fn start() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--check-runtime") => return runtime::check(),
        Some(option @ ("--install-shortcuts" | "--remove-shortcuts")) => {
            let message =
                shortcuts::change(update::Package::current(), option == "--remove-shortcuts")?;
            println!("{message}");
            return Ok(());
        }
        Some("--install-icons") => {
            let dir = args.next().ok_or("Provide a folder for --install-icons.")?;
            return brand::install(std::path::Path::new(&dir));
        }
        _ => {}
    }
    // GTK may consume the launcher's startup ID during initialization.
    let token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty()));
    if activate_running_window(token.as_deref()) {
        return Ok(());
    }
    let desktop_id = indicator::desktop_id();
    glib::set_prgname(Some(desktop_id));
    glib::set_application_name(TITLE);
    gtk::init().map_err(|e| e.to_string())?;
    gtk::gdk::set_program_class(desktop_id);
    let interfaces = if_addrs::get_if_addrs().map_err(|e| e.to_string())?;
    let ip = lan(&interfaces).ok_or("Connect to your local Wi-Fi or Ethernet first.")?;
    let path = format!("/{}/", uuid::Uuid::new_v4());
    let local = std::net::SocketAddrV4::new(ip, protocol::PORT);
    let (origin, url) = connection::pairing_link(local.into(), &path);
    let state = State::default();
    let _volume = state.borrow().master.watch();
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
    let addr = gio::InetSocketAddress::new(
        &gio::InetAddress::from_string(&ip.to_string()).unwrap(),
        local.port(),
    );
    server
        .listen(&addr, soup::ServerListenOptions::empty())
        .map_err(|e| format!("{e}. Close the other audio shortcut first."))?;
    let pix = ui::pairing_code(&url)?;
    let window = ui::build(&url, &pix, &native, &priority, state.clone())?;
    window.show_all();
    let _indicator = ui::indicator(&window).map_err(|e| eprintln!("Tray icon unavailable: {e}"));
    for sig in [2, 15] {
        let st = state.clone();
        glib::unix_signal_add_local_once(sig, move || session::request_quit(&st));
    }
    let monitor = monitor_session(&state);
    gtk::main();
    monitor.abort();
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
    str0m::crypto::from_feature_flags().install_process_default();
    if let Err(e) = start() {
        eprintln!("{e}");
        if gtk::is_initialized_main_thread() {
            let dialog = gtk::MessageDialog::new(
                None::<&gtk::Window>,
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Error,
                gtk::ButtonsType::Close,
                &e,
            );
            dialog.set_title(TITLE);
            dialog.run();
            dialog.close();
        }
        std::process::exit(1)
    }
}

#[test]
fn lan_uses_a_private_ethernet_or_wifi_address() {
    use if_addrs::{IfAddr, IfOperStatus, Ifv4Addr, Interface};
    let iface = |name: &str, ip: &str| Interface {
        name: name.into(),
        index: None,
        addr: IfAddr::V4(Ifv4Addr {
            ip: ip.parse().unwrap(),
            netmask: Ipv4Addr::new(255, 255, 255, 0),
            prefixlen: 24,
            broadcast: None,
        }),
        oper_status: IfOperStatus::Up,
        is_p2p: false,
    };
    let mut addresses = vec![
        iface("lo", "127.0.0.1"),
        iface("tailscale0", "10.0.0.2"),
        iface("eth0", "192.0.2.1"),
        Interface {
            oper_status: IfOperStatus::Down,
            ..iface("enp2s0", "10.0.0.3")
        },
        Interface {
            is_p2p: true,
            ..iface("eth1", "10.0.0.4")
        },
    ];
    assert_eq!(lan(&addresses), None);
    addresses.push(iface("wlan0", "192.168.1.10"));
    assert_eq!(lan(&addresses), Some(Ipv4Addr::new(192, 168, 1, 10)));
    assert_eq!(
        lan(&[iface("enp2s0", "172.16.0.2")]),
        Some(Ipv4Addr::new(172, 16, 0, 2))
    );
}
