use super::*;
use crate::{brand, indicator, run, serve, ui};
use glib::translate::IntoGlib;
use gtk::prelude::*;
use soup::prelude::ServerExt;
use soup::prelude::{SessionExt, SessionExtManual};
use std::net::Ipv4Addr;

fn find_button(widget: &gtk::Widget, name: &str) -> Option<gtk::Button> {
    if widget.widget_name() == name {
        return widget.clone().downcast().ok();
    }
    widget
        .downcast_ref::<gtk::Container>()?
        .children()
        .iter()
        .find_map(|child| find_button(child, name))
}

fn menu_labels(widget: &gtk::Widget, labels: &mut Vec<String>) {
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        labels.push(label.text().to_string());
    } else if let Some(container) = widget.downcast_ref::<gtk::Container>() {
        for child in container.children() {
            menu_labels(&child, labels);
        }
    }
}

async fn until(mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "Session timed out"
        );
        glib::timeout_future(Duration::from_millis(10)).await;
    }
}

async fn activate_indicator(bus: &gio::DBusConnection) {
    bus.call_future(
        Some(indicator::NAME),
        indicator::PATH,
        indicator::ITEM,
        "Activate",
        Some(&(0i32, 0i32).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        2000,
    )
    .await
    .unwrap();
}

async fn indicator_visible(bus: &gio::DBusConnection) -> bool {
    bus.call_future(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&(indicator::NAME,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        2000,
    )
    .await
    .unwrap()
    .child_get(0)
}

#[test]
#[ignore = "run with bash tests/desktop.sh and an isolated audio server"]
fn desktop_session() {
    let runtime = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{runtime}/pulse/native")
    );
    assert_eq!(std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap(), runtime);
    let output = || run("pactl", &["get-default-sink"]).unwrap();
    assert_eq!(output(), "isolated_test_output");
    gtk::init().unwrap();
    let log = diagnostics::directory().join("diagnostics.jsonl");
    assert_eq!(
        log,
        std::path::Path::new(&runtime).join("state/anyspeaker/diagnostics.jsonl")
    );
    let fixture = std::fs::read_to_string(format!("{runtime}/phone.json")).unwrap();
    let report = format!("diag:{fixture}");
    let state = State::default();
    let native = ui::direct_capture_option();
    assert!(!native.is_active());
    let origin = "http://127.0.0.1";
    let priority = ui::wifi_priority_option();
    assert!(priority.is_active());
    // Use a placeholder image and a loopback URL for the window activation checks.
    let window = ui::build(
        origin,
        &brand::icon(32).unwrap(),
        &native,
        &priority,
        state.clone(),
    )
    .unwrap();
    let stop_button = find_button(window.upcast_ref(), "stop-stream").unwrap();
    let menu = native.ancestor(gtk::Popover::static_type()).unwrap();
    assert_eq!(menu.widget_name(), "settings-menu");
    let mut labels = Vec::new();
    menu_labels(&menu, &mut labels);
    assert!(labels.ends_with(&[
        "Uninstall AnySpeaker…".into(),
        "Check for updates…".into(),
        format!("Version {}", crate::update::VERSION),
    ]));
    let version = find_button(&menu, "project-link")
        .unwrap()
        .downcast::<gtk::LinkButton>()
        .unwrap();
    assert_eq!(version.uri().as_deref(), Some(protocol::PROJECT));
    assert_eq!(
        version.label().as_deref(),
        labels.last().map(String::as_str)
    );
    let logs = find_button(&menu, "open-diagnostics").unwrap();
    assert!(!logs.is_sensitive());
    assert!(priority.ancestor(gtk::Popover::static_type()).is_none());
    assert_eq!(window.title().as_deref(), Some("AnySpeaker"));
    assert_eq!(stop_button.label().as_deref(), Some("Stop"));
    window.show_all();
    assert!(!stop_button.get_visible());
    window.hide();
    let server = serve(
        origin,
        std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, protocol::PORT),
        "/test/",
        state.clone(),
        native.clone(),
        priority.clone(),
    );
    server
        .listen_local(0, soup::ServerListenOptions::IPV4_ONLY)
        .unwrap();
    let url = format!("ws://127.0.0.1:{}/test-stream", server.uris()[0].port());
    let client = soup::Session::new();
    let connect = || {
        client.websocket_connect_async_future(
            &soup::Message::new("GET", &url).unwrap(),
            Some(origin),
            &["anyspeaker-v3"],
            glib::Priority::DEFAULT,
        )
    };
    glib::MainContext::default().block_on(async {
        // As for the page and icons, always send a version parameter.
        // soup3 0.5.0 expects a non-null query table in the handler.
        for (file, expected) in [
            ("opus.wasm", include_bytes!("../../assets/opus.wasm").as_slice()),
            ("opus-LICENSE.txt", include_bytes!("../../assets/opus-LICENSE.txt").as_slice()),
        ] {
            let endpoint = format!("http://127.0.0.1:{}/test/{file}?v=1", server.uris()[0].port());
            let request = soup::Message::new("GET", &endpoint).unwrap();
            let result = client
                .send_and_read_future(&request, glib::Priority::DEFAULT)
                .await.unwrap();
            assert_eq!(result.as_ref(), expected);
        }
        let bus = gio::bus_get_future(gio::BusType::Session).await.unwrap();
        // Stand in for the Plasma tray on the isolated test session bus.
        let watcher = "org.kde.StatusNotifierWatcher";
        let info = gio::DBusNodeInfo::for_xml(
            "<node><interface name='org.kde.StatusNotifierWatcher'>
                <method name='RegisterStatusNotifierItem'><arg type='s' direction='in'/></method>
             </interface></node>",
        )
        .unwrap();
        let (tx, registered) = mpsc::channel::<String>();
        let object = bus
            .register_object(
                "/StatusNotifierWatcher",
                &info.lookup_interface(watcher).unwrap(),
                move |_, _, _, _, _, args, invocation| {
                    let _ = tx.send(args.child_get(0));
                    invocation.return_value(None);
                },
                |_, _, _, _, _| unreachable!(),
                |_, _, _, _, _, _| false,
            )
            .unwrap();
        let owner = gio::bus_own_name_on_connection(
            &bus,
            watcher,
            gio::BusNameOwnerFlags::NONE,
            |_, _| {},
            |_, _| {},
        );
        assert!(!indicator_visible(&bus).await);
        let icon = ui::indicator(&window).unwrap();
        until(|| registered.try_recv().is_ok_and(|name| name == indicator::NAME)).await;
        assert!(indicator_visible(&bus).await);
        assert!(!window.is_visible());
        activate_indicator(&bus).await;
        assert!(window.is_visible());
        window.hide();
        assert_eq!(state.borrow().status(), "idle");
        let modes = ["eq:video:music", "pcm", "pcm24", "pcm24", "flac", "flac", "video:ima", "ima"];
        for (index, mode) in modes.iter().enumerate() {
            // Exercise the app's launch default before testing both capture paths.
            if index != 0 {
                native.set_active(index % 2 == 0);
                priority.set_active(index % 2 == 0);
            }
            let socket = connect().await.unwrap();
            let (tx, rx) = mpsc::channel();
            socket.connect_message(move |_, kind, b| {
                let _ = tx.send((kind, b.to_vec()));
            });
            socket.send_text(mode);
            socket.send_text(&report); // no consent on a new connection
            socket.send_text("ping:123");
            let mut saw_visualiser = false;
            let mut pong = false;
            let mut received = 0;
            let mut ages = Vec::new();
            let mut times = Vec::new();
            until(|| {
                let _ = poll(&state);
                for (kind, b) in rx.try_iter() {
                    if kind == soup::WebsocketDataType::Binary.into_glib() {
                        if *mode == "ima" {
                            assert_eq!(b.len(), 1044);
                        }
                        let count = if let Some((codec, true, _)) = protocol::playback(mode) {
                            assert_eq!(b.len(), if codec == "music" { 264 } else { 536 });
                            if codec == "music" {
                                assert_eq!(b[24] & 4, 4, "expected coupled stereo Opus");
                            }
                            ages.push(u32::from_le_bytes(b[20..24].try_into().unwrap()));
                            times.push(u32::from_le_bytes(b[..4].try_into().unwrap()));
                            protocol::sample_frames(codec, &b[24..]).unwrap()
                        } else {
                            protocol::sample_frames(mode, &b[20..]).unwrap()
                        };
                        if received == 0 {
                            let flight = u32::from_le_bytes(b[12..16].try_into().unwrap());
                            assert_eq!(flight, count / 48);
                        }
                        let seq = u32::from_le_bytes(b[8..12].try_into().unwrap());
                        assert_eq!(received, seq);
                        socket.send_text(&format!("ack:{seq}"));
                        received += 1;
                    } else if b == b"pong:123" {
                        pong = true;
                    } else {
                        assert!(b.starts_with(b"viz:"), "{}", String::from_utf8_lossy(&b));
                        assert_eq!(b.len(),44);
                        saw_visualiser=true;
                    }
                }
                pong && received >= if index == 0 { 100 } else { 5 }
            })
            .await;
            if index == 0 { assert!(saw_visualiser); }
            {
                let session=state.borrow();
                let active=session.active.as_ref().unwrap();
                assert_eq!(active.network.priority,priority.is_active());
                assert!(active.network.latest.is_some());
            }
            assert!(output().starts_with("anyspeaker_"));
            assert_eq!(
                state.borrow().active.as_ref().unwrap().native,
                native.is_active()
            );
            assert!(registered.try_recv().is_err());
            assert!(indicator_visible(&bus).await);
            assert!(!state.borrow().stopped_by_pc);
            until(|| stop_button.get_visible()).await;
            assert!(stop_button.is_sensitive());
            assert!(!native.is_sensitive());
            if index == 0 {
                ages.sort_unstable();
                assert!(ages[ages.len()/2] < u32::MAX);
                println!("Video sync: {} packets, median capture age {} ms, p95 {} ms, longest capture interval {} ms",
                    received, ages[ages.len()/2], ages[ages.len()*95/100],
                    times.windows(2).map(|pair| pair[1]-pair[0]).max().unwrap());
                let properties = bus
                    .call_future(
                        Some(indicator::NAME),
                        indicator::PATH,
                        "org.freedesktop.DBus.Properties",
                        "GetAll",
                        Some(&(indicator::ITEM,).to_variant()),
                        None,
                        gio::DBusCallFlags::NONE,
                        2000,
                    )
                    .await
                    .unwrap()
                    .child_get::<std::collections::HashMap<String, glib::Variant>>(0);
                assert_eq!(properties["Status"].str(), Some("Active"));
                assert_eq!(properties["Id"].str(), Some("anyspeaker"));
                assert_eq!(properties["Title"].str(), Some("AnySpeaker"));
                assert_eq!(properties["ToolTip"].child_get::<String>(3), "Show AnySpeaker");
                assert_eq!(properties["IconName"].str(), Some("anyspeaker"));
                assert_eq!(properties["IconPixmap"].n_children(), 1);
                assert_eq!(properties["ItemIsMenu"].get(), Some(false));
                let rx_for_player = rx;
                let other = connect().await.unwrap();
                let (tx, rx) = mpsc::channel();
                other.connect_message(move |_, _, b| {
                    let _ = tx.send(b.to_vec());
                });
                other.send_text("diag:on");
                other.send_text(&report);
                other.send_text("pcm");
                until(|| {
                    rx.try_recv()
                        .is_ok_and(|s| s.starts_with(b"Error: Another player"))
                })
                .await;
                other.close(1000, None);
                assert!(state.borrow().active.as_ref().unwrap().sharing.is_none());
                assert!(!log.exists());
                socket.send_text("diag:on");
                socket.send_text(&report);
                socket.send_text(&report); // immediate duplicate should be rate limited
                until(|| rx_for_player.try_iter().any(|(_, b)| b == b"diag:saved")).await;
                until(|| logs.is_sensitive()).await;
                let line = std::fs::read_to_string(&log).unwrap();
                let record: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(record["codec"], "music");
                assert_eq!(record["tcp"]["wifi_priority"],true);
                assert!(record["tcp"]["samples"].as_u64().unwrap()>0);
                assert!(record["tcp"]["send_queue_max_bytes"].is_u64());
                assert!(record["tcp"]["rtt_max_ms"].is_u64());
                assert_eq!(record["speaker_eq"], true);
                assert_eq!(record["direct_pipewire"], false);
                assert_eq!(
                    record["report"],
                    serde_json::from_str::<serde_json::Value>(&fixture).unwrap()
                );
                socket.send_text("diag:off");
                glib::timeout_future(Duration::from_millis(1050)).await;
                socket.send_text(&report);
                socket.send_text("ping:321");
                until(|| rx_for_player.try_iter().any(|(_, b)| b == b"pong:321")).await;
                assert!(state.borrow().active.as_ref().unwrap().sharing.is_none());
                activate_indicator(&bus).await;
                assert!(window.is_visible());
                window.hide();
                let _ = poll(&state);
                assert!(!state.borrow().stopped_by_pc);
                assert!(state.borrow().active.as_ref().unwrap().sender.is_some());
                socket.send_text("ping:456");
                until(|| rx_for_player.try_iter().any(|(_, b)| b == b"pong:456")).await;
                stop_button.emit_clicked();
                until(|| {
                    let _ = poll(&state);
                    rx_for_player.try_iter().any(|(_, b)| b == b"stopped")
                })
                .await;
                assert!(!state.borrow().quitting);
                assert!(state.borrow().stopped_by_pc);
            } else if index == 1 || index == 6 {
                // Keep the WebSocket open but withhold ACKs. The desktop
                // should stop queueing old audio and then send a fresh block.
                until(|| state.borrow().active.as_ref().unwrap().flow.congested()).await;
                glib::timeout_future(Duration::from_millis(100)).await;
                let mut last = None;
                let mut requests=0;
                {
                    let mut session=state.borrow_mut();
                    let active=session.active.as_mut().unwrap();
                    assert!(active.flow.under_pressure());
                    active.new_levels=true;
                    assert!(active.visualiser().is_none());
                    assert!(!active.new_levels);
                }
                for (kind, b) in rx.try_iter() {
                    if b==b"ack?" { requests+=1; }
                    if kind == soup::WebsocketDataType::Binary.into_glib() {
                        let outstanding = u32::from_le_bytes(b[12..16].try_into().unwrap());
                        assert!(outstanding <= if index==6 {260} else {2250});
                        last = Some(u32::from_le_bytes(b[8..12].try_into().unwrap()));
                    }
                }
                assert_eq!(requests,1);
                let last = last.unwrap();
                // Leave 84 ms in flight for video to verify partial recovery.
                let receipt=if index==6 {last-8} else {last};
                socket.send_text(&format!("ack:{receipt}"));
                until(|| {
                    rx.try_iter().any(|(kind, b)| {
                        if kind != soup::WebsocketDataType::Binary.into_glib() {
                            return false;
                        }
                        let seq = u32::from_le_bytes(b[8..12].try_into().unwrap());
                        let skipped = u32::from_le_bytes(b[16..20].try_into().unwrap());
                        seq > last + 1 && skipped > 0
                    })
                })
                .await;
                state.borrow_mut().active.as_mut().unwrap().last =
                    Instant::now() - Duration::from_secs(10);
            } else if *mode == "pcm24" {
                // A signal below one 16-bit step must survive the actual
                // virtual sink, monitor, spectrum and WebSocket path.
                let tone = gst::parse_launch(&format!(
                    "audiotestsrc is-live=true wave=sine freq=500 volume=0.00001 ! \
                     audio/x-raw,format=F32LE,rate=48000,channels=2 ! pulsesink device={}",
                    output()
                ))
                .unwrap();
                use gst::prelude::ElementExt;
                tone.set_state(gst::State::Playing).unwrap();
                until(|| {
                    rx.try_iter().any(|(kind, b)| {
                        if kind != soup::WebsocketDataType::Binary.into_glib() {
                            return false;
                        }
                        let seq = u32::from_le_bytes(b[8..12].try_into().unwrap());
                        socket.send_text(&format!("ack:{seq}"));
                        let peak = b[20..]
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .map(|s| {
                                (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8).unsigned_abs()
                            })
                            .max()
                            .unwrap();
                        (65..=110).contains(&peak)
                    })
                })
                .await;
                tone.set_state(gst::State::Null).unwrap();
                socket.close(1000, None);
            } else if index == 4 {
                stop_button.emit_clicked();
                until(|| rx.try_iter().any(|(_, b)| b == b"stopped")).await;
                assert!(!state.borrow().quitting);
                assert!(state.borrow().stopped_by_pc);
            } else if matches!(*mode,"flac" | "video:ima") {
                socket.close(1000, None);
            } else {
                std::fs::write(format!("{runtime}/stall"), "").unwrap();
                let close = gtk::gdk::Event::new(gtk::gdk::EventType::Delete);
                window.emit_by_name::<bool>("delete-event", &[&close]);
                assert!(state.borrow().quitting);
                assert!(state.borrow().active.is_some());
            }
            let mut polls = 0;
            until(|| {
                polls += 1;
                let _ = poll(&state);
                state.borrow().active.is_none()
            })
            .await;
            assert!(indicator_visible(&bus).await);
            // Stop disappears before the route is ready for capture changes.
            until(|| native.is_sensitive()).await;
            assert!(!stop_button.get_visible());
            if index == 0 || index == 4 {
                // A phone that missed the stop message must not restart audio.
                let retry = connect().await.unwrap();
                let (tx, rx) = mpsc::channel();
                retry.connect_message(move |_, _, b| {
                    let _ = tx.send(b.to_vec());
                });
                retry.send_text(&format!("resume:{mode}"));
                until(|| rx.try_recv().is_ok_and(|b| b == b"stopped")).await;
                assert!(state.borrow().active.is_none());
            }
            if index == modes.len() - 1 {
                assert!(polls > 10, "cleanup blocked the GLib loop");
                assert!(state
                    .borrow()
                    .warning
                    .as_deref()
                    .unwrap()
                    .contains("timed out"));
            } else {
                assert_eq!(state.borrow().warning, None);
                assert_eq!(output(), "isolated_test_output");
            }
            assert!(!run("pactl", &["list", "short", "sinks"])
                .unwrap()
                .contains("anyspeaker_"));
        }
        drop(icon);
        assert!(!indicator_visible(&bus).await);
        gio::bus_unown_name(owner);
        bus.unregister_object(object).unwrap();
    });
    assert_eq!(std::fs::read_to_string(log).unwrap().lines().count(), 1);
    ServerExt::disconnect(&server);
}
