use super::*;
use crate::{indicator, run, serve, ui};
use glib::translate::IntoGlib;
use gtk::prelude::*;
use soup::prelude::ServerExt;
use soup::prelude::{SessionExt, SessionExtManual};
use std::net::Ipv4Addr;

fn find_button(widget: &gtk::Widget, name: &str) -> Option<gtk::Button> {
    find_widget(widget, name)?.downcast().ok()
}

fn find_widget(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    widget
        .downcast_ref::<gtk::Container>()?
        .children()
        .iter()
        .find_map(|child| find_widget(child, name))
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

fn output() -> String {
    run("pactl", &["get-default-sink"]).unwrap()
}

const FULL_VOLUME: (u64, u64, bool) = (65_536, 65_536, false);

fn sink_volume(name: &str) -> (u64, u64, bool) {
    // pactl 16 produces JSON for list, but its single-property queries
    // still return localised text.
    let sinks: Vec<serde_json::Value> =
        serde_json::from_str(&run("pactl", &["--format=json", "list", "sinks"]).unwrap()).unwrap();
    let levels = sinks.iter().find(|s| s["name"] == name).unwrap();
    let channel = |name: &str| levels["volume"][name]["value"].as_u64().unwrap();
    (
        channel("front-left"),
        channel("front-right"),
        levels["mute"].as_bool().unwrap(),
    )
}

fn set_output(op: &str, values: &[&str]) {
    let mut args = vec![op, "@DEFAULT_SINK@"];
    args.extend_from_slice(values);
    run("pactl", &args).unwrap();
}

type Messages = mpsc::Receiver<(i32, Vec<u8>)>;

fn subscribe(socket: &Socket) -> Messages {
    let (tx, rx) = mpsc::channel();
    socket.connect_message(move |_, kind, b| {
        let _ = tx.send((kind, b.to_vec()));
    });
    rx
}

async fn reply(state: &State, messages: &Messages) -> String {
    let mut response = None;
    until(|| {
        let _ = poll(state);
        response = messages.try_iter().find_map(|(kind, bytes)| {
            (kind == soup::WebsocketDataType::Text.into_glib()
                && !bytes.starts_with(b"viz:")
                && bytes != b"ack?")
                .then(|| String::from_utf8(bytes).unwrap())
        });
        response.is_some()
    })
    .await;
    response.unwrap()
}

// Wait for audio sent after a round trip, not frames queued before a peer left.
async fn fresh_audio(state: &State, socket: &Socket, messages: &Messages, codec: &str) {
    socket.send_text("ping:1");
    assert_eq!(reply(state, messages).await, "pong:1");
    until(|| {
        let _ = poll(state);
        messages.try_iter().any(|(kind, b)| {
            if kind != soup::WebsocketDataType::Binary.into_glib() {
                assert!(!b.starts_with(b"Error:"), "{}", String::from_utf8_lossy(&b));
                return false;
            }
            protocol::sample_frames(codec, &b[20..]).unwrap();
            let seq = u32::from_le_bytes(b[8..12].try_into().unwrap());
            socket.send_text(&format!("ack:{seq}"));
            true
        })
    })
    .await;
}

async fn media_reply(
    state: &State,
    socket: &Socket,
    messages: &Messages,
    command: &str,
) -> serde_json::Value {
    socket.send_text(command);
    let mut response = None;
    until(|| {
        let _ = poll(state);
        for (kind, bytes) in messages.try_iter() {
            if kind == soup::WebsocketDataType::Binary.into_glib() {
                let seq = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
                socket.send_text(&format!("ack:{seq}"));
            } else if let Some(json) = bytes.strip_prefix(b"media:") {
                response = Some(serde_json::from_slice(json).unwrap());
                return true;
            }
        }
        false
    })
    .await;
    response.unwrap()
}

// The sink name contains the PID and can be reused after a teardown. Check
// the actual default sink's index so a newly created output cannot pass.
fn streaming_sink_index() -> u32 {
    let sink = output();
    assert!(sink.starts_with("anyspeaker_"), "Unexpected output: {sink}");
    run("pactl", &["list", "short", "sinks"])
        .unwrap()
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            let index = fields.next()?.parse().ok()?;
            (fields.next()? == sink).then_some(index)
        })
        .expect("Missing AnySpeaker sink")
}

async fn preset_switches(
    state: &State,
    stop: &gtk::Button,
    open: impl AsyncFn(&str) -> (Socket, Messages),
) {
    let (page, messages) = open("pair").await;
    let paired = reply(state, &messages).await;
    let id = paired.strip_prefix("paired:").unwrap();
    page.send_text("switch");
    assert_eq!(reply(state, &messages).await, "switch:ready");
    assert_eq!(state.borrow().status(), "idle");
    assert_eq!(output(), "isolated_test_output");
    let original = sink_volume("isolated_test_output");

    // A second listener would mask the loss of the last route reference.
    for action in ["resume", "cancel", "timeout", "stop"] {
        page.send_text("ping:1");
        assert_eq!(reply(state, &messages).await, "pong:1");
        let (stream, rx) = open(&format!("listen:{id}:pcm")).await;
        fresh_audio(state, &stream, &rx, "pcm").await;
        assert_eq!(state.borrow().counts(), (1, 1));
        let sink = streaming_sink_index();
        page.send_text("switch");
        assert_eq!(reply(state, &messages).await, "switch:ready");
        stream.close(1000, None);
        until(|| {
            let _ = poll(state);
            state.borrow().status() == "connecting" && stop.get_visible()
        })
        .await;
        glib::timeout_future(Duration::from_millis(150)).await;
        let _ = poll(state);
        assert_eq!(streaming_sink_index(), sink);
        let start = Instant::now();
        match action {
            "resume" => {
                // The output stays pinned even between playback sockets.
                let name = output();
                set_output("set-sink-volume", &["40%"]);
                until(|| sink_volume(&name) == FULL_VOLUME).await;
                // A WebRTC offer can go unanswered and fall back to Adaptive.
                // Negotiation alone must not release the reserved output.
                let (rtc, rx) = open(&format!("listen:{id}:resume:rtc256")).await;
                assert!(reply(state, &rx).await.starts_with("v=0"));
                glib::timeout_future(Duration::from_millis(150)).await;
                assert_eq!(streaming_sink_index(), sink);
                rtc.close(1000, None);
                glib::timeout_future(Duration::from_millis(150)).await;
                let _ = poll(state);
                assert_eq!(streaming_sink_index(), sink);
                let (next, rx) = open(&format!("listen:{id}:resume:music")).await;
                fresh_audio(state, &next, &rx, "music").await;
                assert_eq!(streaming_sink_index(), sink);
                assert_eq!(sink_volume(&name), FULL_VOLUME);
                next.close(1000, None);
            }
            "cancel" => page.send_text("switch:cancel"),
            "timeout" => {} // The paired page never starts a replacement.
            "stop" => stop.emit_clicked(),
            _ => unreachable!(),
        }
        until(|| {
            let _ = poll(state);
            matches!(state.borrow().status(), "idle" | "warning")
        })
        .await;
        // A forgotten hold would eventually restore audio on its own.
        if action == "timeout" {
            assert!(start.elapsed() >= protocol::SWITCH_TIMEOUT - Duration::from_secs(1));
        } else {
            assert!(start.elapsed() < protocol::SWITCH_TIMEOUT / 2, "{action}");
        }
        assert_eq!(output(), "isolated_test_output");
        assert_eq!(sink_volume("isolated_test_output"), original);
        assert!(!run("pactl", &["list", "short", "sinks"])
            .unwrap()
            .contains("anyspeaker_"));
    }
    let (retry, rx) = open(&format!("listen:{id}:resume:pcm")).await;
    assert_eq!(reply(state, &rx).await, "stopped");
    until(|| retry.state() == WebsocketState::Closed).await;
    assert_eq!(retry.close_code(), 4001);
    page.close(1000, None);
    until(|| state.borrow().pairs.is_empty()).await;
}

async fn desktop_preview(state: &State, window: &gtk::Window, file: &str) {
    if let Some(dir) = std::env::var_os("ANYSPEAKER_TEST_PREVIEWS") {
        window.show();
        for _ in 0..24 {
            let _ = poll(state);
            glib::timeout_future(Duration::from_millis(10)).await;
        }
        let image = gtk::cairo::ImageSurface::create(
            gtk::cairo::Format::ARgb32,
            window.allocated_width(),
            window.allocated_height(),
        )
        .unwrap();
        window.draw(&gtk::cairo::Context::new(&image).unwrap());
        image
            .write_to_png(
                &mut std::fs::File::create(std::path::Path::new(&dir).join(file)).unwrap(),
            )
            .unwrap();
        window.hide();
    }
}

async fn paired_listeners(
    state: &State,
    stop: &gtk::Button,
    window: &gtk::Window,
    calls: &mpsc::Receiver<String>,
    connect: impl AsyncFn() -> Socket,
) -> String {
    let open = async |request: &str| {
        let ws = connect().await;
        let rx = subscribe(&ws);
        ws.send_text(request);
        (ws, rx)
    };
    let spectrum = find_widget(window.upcast_ref(), "spectrum").unwrap();
    let paired = find_widget(window.upcast_ref(), "paired-icon").unwrap();
    let add = find_button(window.upcast_ref(), "add-device").unwrap();
    let copy = find_button(window.upcast_ref(), "copy-link").unwrap();
    assert_eq!(copy.label().as_deref(), Some("Copy Share Link"));
    // Exercise the reset after copying without replacing the desktop clipboard.
    copy.set_label("Link copied");
    let warning = find_button(window.upcast_ref(), "firewall-warning").unwrap();
    assert!(!warning.get_visible());
    assert!(find_button(window.upcast_ref(), "firewall-setup").is_none());
    let (first, first_rx) = open("pair").await;
    let a = reply(state, &first_rx).await;
    until(|| add.get_visible() && !copy.get_visible()).await;
    assert!(paired.get_visible() && !spectrum.get_visible());
    desktop_preview(state, window, "desktop-paired.png").await;
    add.emit_clicked();
    until(|| copy.get_visible() && add.label().as_deref() == Some("Hide QR code")).await;
    assert_eq!(copy.label().as_deref(), Some("Copy Share Link"));
    assert!(!paired.get_visible() && !spectrum.get_visible());
    let (second, second_rx) = open("pair").await;
    let b = reply(state, &second_rx).await;
    until(|| !copy.get_visible() && add.label().as_deref() == Some("Add device")).await;
    let a = a.strip_prefix("paired:").unwrap();
    let b = b.strip_prefix("paired:").unwrap();
    assert_ne!(a, b);
    assert_eq!(state.borrow().counts(), (2, 0));
    assert_eq!(output(), "isolated_test_output");
    let disconnect =
        |number| find_button(window.upcast_ref(), &format!("disconnect-device-{number}")).unwrap();
    let one = disconnect(1);
    let keep = disconnect(2);
    for name in ["master-volume", "device-volume-1", "device-volume-2"] {
        assert!(find_widget(window.upcast_ref(), name).is_none());
    }
    // A muted, unbalanced PC output must remain untouched even when
    // AnySpeaker starts streaming at full volume.
    set_output("set-sink-volume", &["16384", "32768"]);
    set_output("set-sink-mute", &["1"]);
    let original = (16_384, 32_768, true);
    assert_eq!(sink_volume("isolated_test_output"), original);

    // An unanswered WebRTC offer must leave desktop audio alone. Cancel
    // negotiation and let the same paired page fall back to Adaptive.
    let (rtc, rtc_rx) = open(&format!("listen:{a}:gain:60:rtc256")).await;
    assert!(reply(state, &rtc_rx).await.starts_with("v=0"));
    // A negotiating socket can exchange heartbeats but cannot change the track.
    rtc.send_text("media:next");
    rtc.send_text("rtc:timeout");
    rtc.send_text("ping:7");
    assert_eq!(reply(state, &rtc_rx).await, "pong:7");
    let status = find_widget(window.upcast_ref(), "status")
        .unwrap()
        .downcast::<gtk::Label>()
        .unwrap();
    until(|| status.text() == "Connecting…" && stop.get_visible()).await;
    assert_eq!(state.borrow().counts(), (2, 0));
    assert!(state.borrow().devices().iter().all(|d| !d.playing));
    assert!(calls.try_recv().is_err());
    assert_eq!(output(), "isolated_test_output");
    assert_eq!(sink_volume("isolated_test_output"), original);
    assert!(!run("pactl", &["list", "short", "sinks"])
        .unwrap()
        .contains("anyspeaker_"));
    rtc.close(1000, None);
    until(|| {
        let _ = poll(state);
        state.borrow().active.is_empty()
    })
    .await;
    assert_eq!(state.borrow().counts(), (2, 0));

    let (pcm, pcm_rx) = open(&format!("listen:{a}:resume:gain:60:pcm")).await;
    let (music, music_rx) = open(&format!("listen:{b}:gain:80:music")).await;
    fresh_audio(state, &pcm, &pcm_rx, "pcm").await;
    fresh_audio(state, &music, &music_rx, "music").await;
    assert_eq!(state.borrow().counts(), (2, 2));
    let sink = output();
    assert!(sink.starts_with("anyspeaker_"));
    assert_eq!(sink_volume(&sink), FULL_VOLUME);
    assert_eq!(sink_volume("isolated_test_output"), original);
    let (number, peer) = state.borrow().udp_warning().unwrap();
    assert_eq!(peer, Ipv4Addr::LOCALHOST);
    assert_eq!(number, state.borrow().devices()[0].number);
    until(|| warning.get_visible()).await;
    assert!(warning.label().unwrap().contains("UDP 8090"));
    // Old players only receive accent changes. New players get both colours
    // together, including scheme changes with the same accent.
    let theme = state.borrow().desktop_theme;
    let accent = crate::palette::hex(theme.accent);
    first.send_text("theme");
    assert_eq!(reply(state, &first_rx).await, format!("accent:{accent}"));
    state.borrow_mut().desktop_theme.accent = [0xbf, 0x4c, 0x73];
    assert_eq!(reply(state, &first_rx).await, "accent:#bf4c73");
    assert!(second_rx.try_recv().is_err());
    state.borrow_mut().desktop_theme.dark = false;
    second.send_text("appearance");
    assert_eq!(reply(state, &second_rx).await, "appearance:light:#bf4c73");
    state.borrow_mut().desktop_theme.dark = true;
    assert_eq!(reply(state, &second_rx).await, "appearance:dark:#bf4c73");
    assert!(first_rx.try_recv().is_err());
    state.borrow_mut().desktop_theme = theme;
    assert_eq!(reply(state, &first_rx).await, format!("accent:{accent}"));
    let scheme = if theme.dark { "dark" } else { "light" };
    assert_eq!(
        reply(state, &second_rx).await,
        format!("appearance:{scheme}:{accent}")
    );
    let (duplicate, duplicate_rx) = open(&format!("listen:{a}:music")).await;
    assert_eq!(reply(state, &duplicate_rx).await, protocol::PAIR_BUSY);
    duplicate.close(1000, None);
    let volume = |token: &str| {
        state
            .borrow()
            .live()
            .find(|s| s.token.as_deref() == Some(token))
            .unwrap()
            .volume
            .get()
    };
    assert_eq!((volume(a), volume(b)), (60, 80));
    pcm.send_text("volume:25");
    assert_eq!(reply(state, &pcm_rx).await, "volume:25");
    assert_eq!((volume(a), volume(b)), (25, 80));
    // Older clients can still update their own level via the pairing protocol.
    first.send_text("mixer");
    second.send_text("mixer");
    assert_eq!(reply(state, &first_rx).await, "mix:0:25:100");
    assert_eq!(reply(state, &second_rx).await, "mix:0:80:100");
    pcm.send_text("master:1:20");
    first.send_text("master:0");
    first.send_text("level:1:35");
    assert_eq!(reply(state, &first_rx).await, "mix:1:35:100");
    second.send_text("name:Kitchen");
    assert_eq!(reply(state, &second_rx).await, "named:Kitchen");

    until(|| {
        let mut labels = Vec::new();
        menu_labels(window.upcast_ref(), &mut labels);
        labels.iter().any(|text| text == "Kitchen")
    })
    .await;
    assert_eq!((volume(a), volume(b)), (35, 80));
    assert_eq!(sink_volume(&sink), FULL_VOLUME);
    // Showing the QR code and restoring the device list should preserve
    // the disconnect buttons and any level changes from older players.
    add.emit_clicked();
    until(|| copy.get_visible()).await;
    assert!(spectrum.get_visible() && !paired.get_visible());
    desktop_preview(state, window, "desktop-add.png").await;
    first.send_text("level:2:47");
    assert_eq!(reply(state, &first_rx).await, "mix:2:47:100");
    add.emit_clicked();
    until(|| !copy.get_visible()).await;
    assert_eq!(volume(a), 47);
    assert_eq!(disconnect(1), one);
    assert_eq!(disconnect(2), keep);
    first.send_text("level:3:35");
    assert_eq!(reply(state, &first_rx).await, "mix:3:35:100");
    second.send_text("level:1:70");
    assert_eq!(reply(state, &second_rx).await, "mix:1:70:100");
    assert!(first_rx.try_recv().is_err());
    // Restore both channels and mute independently after external changes.
    set_output("set-sink-volume", &["16384", "81920"]);
    until(|| sink_volume(&sink) == FULL_VOLUME).await;
    set_output("set-sink-mute", &["1"]);
    until(|| sink_volume(&sink) == FULL_VOLUME).await;
    // Acknowledge an older phone's request without changing any levels.
    first.send_text("master:4:75");
    assert_eq!(reply(state, &first_rx).await, "mix:4:35:100");
    assert!(second_rx.try_recv().is_err());
    assert_eq!(sink_volume(&sink), FULL_VOLUME);
    assert_eq!(sink_volume("isolated_test_output"), original);
    assert_eq!((volume(a), volume(b)), (35, 70));
    for name in ["device-volume-1", "device-volume-2"] {
        assert!(find_widget(window.upcast_ref(), name).is_none());
    }
    desktop_preview(state, window, "desktop-mixer.png").await;
    first.send_text("level:5:25");
    assert_eq!(reply(state, &first_rx).await, "mix:5:25:100");
    // A listener cannot turn sharing back on after the desktop disables it.
    first.send_text("now");
    first.send_text("ping:1");
    assert_eq!(reply(state, &first_rx).await, "pong:1");
    assert!(!state.borrow().sharing.enabled());
    state.borrow_mut().sharing.set_enabled(true);
    let message = reply(state, &first_rx).await;
    let details: serde_json::Value =
        serde_json::from_str(message.strip_prefix("now:").unwrap()).unwrap();
    assert!(!message.contains("mpris") && !message.contains("file:") && !message.contains("data:"));
    assert_eq!(details["title"], "Night Drive");
    let track = details["id"].as_str().unwrap();
    assert!(second_rx.try_recv().is_err());
    let seek = format!("media:seek:{track}:31000");
    first.send_text(&seek); // The pairing socket has no transport controls.
    pcm.send_text(&format!("media:seek:{track}:181000"));
    pcm.send_text("media:seek:00000000000000000000000000000000:3000");
    state.borrow_mut().sharing.set_enabled(false);
    until(|| {
        let _ = poll(state);
        first_rx.try_iter().any(|(_, bytes)| bytes == b"now:null")
    })
    .await;
    pcm.send_text(&seek);
    // Only playback sockets can send controls. Both see the same media state.
    first.send_text("media:next");
    first.send_text("ping:2");
    assert_eq!(reply(state, &first_rx).await, "pong:2");
    assert_eq!(
        media_reply(state, &pcm, &pcm_rx, "media:pause").await["paused"],
        true
    );
    assert_eq!(calls.try_recv().unwrap(), "Pause");
    assert_eq!(
        media_reply(state, &music, &music_rx, "media:status").await["paused"],
        true
    );
    assert_eq!(
        media_reply(state, &music, &music_rx, "media:play").await["playing"],
        true
    );
    assert_eq!(calls.try_recv().unwrap(), "Play");

    // Stop Stream closes just the playback socket. The same page can rejoin.
    music.close(1000, None);
    until(|| {
        let _ = poll(state);
        state.borrow().active.len() == 1
    })
    .await;
    assert_eq!(state.borrow().counts(), (2, 1));
    // A stopped page must not change the PC output through another listener.
    second.send_text("master:2:5");
    assert_eq!(reply(state, &second_rx).await, "mix:2:70:100");
    assert_eq!(sink_volume(&sink), FULL_VOLUME);
    second.send_text("level:3:65");
    assert_eq!(reply(state, &second_rx).await, "mix:3:65:100");
    fresh_audio(state, &pcm, &pcm_rx, "pcm").await;
    let (music, music_rx) = open(&format!("listen:{b}:music")).await;
    fresh_audio(state, &music, &music_rx, "music").await;
    assert_eq!(output(), sink);
    assert_eq!((volume(a), volume(b)), (25, 65));
    assert_eq!(state.borrow().devices()[1].label, "Kitchen");
    until(|| stop.get_visible() && stop.label().as_deref() == Some("Stop all")).await;
    // A change racing Stop must never propagate to the original output.
    set_output("set-sink-volume", &["40960", "40960"]);
    stop.emit_clicked();
    assert_eq!(reply(state, &pcm_rx).await, "stopped");
    assert_eq!(reply(state, &music_rx).await, "stopped");
    until(|| {
        let _ = poll(state);
        state.borrow().active.is_empty()
    })
    .await;
    assert_eq!(state.borrow().counts(), (2, 0));
    assert_eq!(output(), "isolated_test_output");
    assert_eq!(sink_volume("isolated_test_output"), original);
    until(|| !warning.get_visible()).await;
    assert!(state.borrow().udp_warning().is_none());
    first.send_text("master:6:15");
    assert_eq!(reply(state, &first_rx).await, "mix:6:25:100");
    assert_eq!(sink_volume("isolated_test_output"), original);
    for (ws, rx) in [(&first, &first_rx), (&second, &second_rx)] {
        ws.send_text("ping:3");
        assert_eq!(reply(state, rx).await, "pong:3");
    }

    // Amplification on the physical output must not reach the next stream.
    set_output("set-sink-volume", &["125%"]);
    set_output("set-sink-mute", &["0"]);
    let amplified = (81_920, 81_920, false);
    assert_eq!(sink_volume("isolated_test_output"), amplified);
    // A manual Play by one listener must not clear the other's Stop barrier.
    let (pcm, pcm_rx) = open(&format!("listen:{a}:pcm")).await;
    fresh_audio(state, &pcm, &pcm_rx, "pcm").await;
    assert_eq!(sink_volume(&output()), FULL_VOLUME);
    assert_eq!(sink_volume("isolated_test_output"), amplified);
    let (_retry, retry_rx) = open(&format!("listen:{b}:resume:music")).await;
    assert_eq!(reply(state, &retry_rx).await, "stopped");
    let (_legacy, legacy_rx) = open("resume:music").await;
    assert_eq!(reply(state, &legacy_rx).await, "stopped");
    assert_eq!(state.borrow().counts(), (2, 1));
    let (music, music_rx) = open(&format!("listen:{b}:music")).await;
    fresh_audio(state, &music, &music_rx, "music").await;
    let sink = output();

    // Expire only the first page's heartbeat while both streams are active.
    state
        .borrow_mut()
        .pairs
        .iter_mut()
        .find(|p| p.token == a)
        .unwrap()
        .last = Instant::now() - Duration::from_secs(10);
    until(|| {
        let _ = poll(state);
        state.borrow().active.len() == 1
            && first.state() == WebsocketState::Closed
            && pcm.state() == WebsocketState::Closed
    })
    .await;
    let (expired, expired_rx) = open(&format!("listen:{a}:pcm")).await;
    assert_eq!(reply(state, &expired_rx).await, protocol::LOST_PAIR);
    expired.close(1000, None);
    assert_eq!(state.borrow().counts(), (1, 1));
    until(|| find_widget(window.upcast_ref(), "disconnect-device-1").is_none()).await;
    assert_eq!(disconnect(2), keep);
    fresh_audio(state, &music, &music_rx, "music").await;
    assert_eq!(output(), sink);

    // Disconnect a second "Kitchen" from the same IP, first idle and then
    // streaming. A stale click must never select the surviving row.
    for (number, playing) in [(3, false), (4, true)] {
        let (page, page_rx) = open("pair").await;
        let paired = reply(state, &page_rx).await;
        let token = paired.strip_prefix("paired:").unwrap();
        page.send_text("name:Kitchen");
        assert_eq!(reply(state, &page_rx).await, "named:Kitchen");
        let stream = if playing {
            let (ws, rx) = open(&format!("listen:{token}:pcm")).await;
            fresh_audio(state, &ws, &rx, "pcm").await;
            Some(ws)
        } else {
            None
        };
        let name = format!("disconnect-device-{number}");
        let status = if playing { "Streaming" } else { "Paired" };
        let detail = format!("Device {number} · {status} · 127.0.0.1");
        until(|| {
            let mut labels = Vec::new();
            menu_labels(window.upcast_ref(), &mut labels);
            labels.contains(&detail) && labels.iter().any(|s| s == "Connected devices")
        })
        .await;
        let button = find_button(window.upcast_ref(), &name).unwrap();
        assert_eq!(button.label().as_deref(), Some("Disconnect"));
        button.emit_clicked();
        button.emit_clicked();
        assert_eq!(state.borrow().counts(), (1, 1));
        let (retry, retry_rx) = open(&format!("listen:{token}:resume:pcm")).await;
        assert_eq!(reply(state, &retry_rx).await, protocol::LOST_PAIR);
        retry.close(1000, None);
        until(|| {
            let _ = poll(state);
            state.borrow().active.len() == 1
                && find_widget(window.upcast_ref(), &name).is_none()
                && page.state() == WebsocketState::Closed
                && stream
                    .as_ref()
                    .is_none_or(|s| s.state() == WebsocketState::Closed)
        })
        .await;
        assert_eq!(page.close_code(), protocol::DISCONNECTED);
        if let Some(ws) = stream {
            assert_eq!(ws.close_code(), protocol::DISCONNECTED);
        }
        assert_eq!(disconnect(2), keep);
        assert_eq!(volume(b), 65);
        fresh_audio(state, &music, &music_rx, "music").await;
        assert_eq!(output(), sink);
    }
    desktop_preview(state, window, "desktop-streaming.png").await;
    // A legacy page occupies a slot while negotiating, but must not
    // change the displayed codec or count as a second playing device.
    let (legacy, legacy_rx) = open("rtc").await;
    assert!(reply(state, &legacy_rx).await.starts_with("v=0"));
    assert_eq!(state.borrow().counts(), (2, 1));
    assert_eq!(state.borrow().status(), "music");
    until(|| stop.label().as_deref() == Some("Stop all")).await;
    keep.emit_clicked();
    until(|| {
        let _ = poll(state);
        state.borrow().active.len() == 1
            && second.state() == WebsocketState::Closed
            && music.state() == WebsocketState::Closed
            && status.text() == "Connecting…"
    })
    .await;
    assert_eq!(second.close_code(), protocol::DISCONNECTED);
    assert_eq!(music.close_code(), protocol::DISCONNECTED);
    assert_eq!(state.borrow().counts(), (1, 0));
    assert!(stop.get_visible() && stop.label().as_deref() == Some("Stop"));
    assert_eq!(output(), "isolated_test_output");
    stop.emit_clicked();
    assert_eq!(state.borrow().status(), "idle");
    assert_eq!(reply(state, &legacy_rx).await, "stopped");
    until(|| {
        let _ = poll(state);
        state.borrow().active.is_empty()
            && legacy.state() == WebsocketState::Closed
            && copy.get_visible()
    })
    .await;
    assert_eq!(state.borrow().counts(), (0, 0));
    assert_eq!(output(), "isolated_test_output");
    assert!(!run("pactl", &["list", "short", "sinks"])
        .unwrap()
        .contains("anyspeaker_"));
    assert_eq!(state.borrow().warning, None);
    assert_eq!(sink_volume("isolated_test_output"), amplified);

    preset_switches(state, stop, &open).await;

    // A phone changing network may lose its pairing socket before its audio
    // socket, or retry while the old socket still looks connected.
    let (page, messages) = open("pair").await;
    let id = reply(state, &messages).await;
    let id = id.strip_prefix("paired:").unwrap();
    page.send_text("name:Desk");
    assert_eq!(reply(state, &messages).await, "named:Desk");
    page.send_text("mixer");
    assert!(reply(state, &messages).await.starts_with("mix:0:"));
    page.send_text("level:4:37");
    assert!(reply(state, &messages).await.starts_with("mix:4:37:"));
    page.send_text("reconnect");
    let ticket = reply(state, &messages).await;
    let rejoin = format!("rejoin:{}", ticket.strip_prefix("reconnect:").unwrap());
    let (socket, rx) = open(&format!("listen:{id}:sync:pcm")).await;
    fresh_audio(state, &socket, &rx, "pcm").await;
    socket.send_text("clock:99");
    let clock = reply(state, &rx).await;
    let pc = clock
        .strip_prefix("clock:99:")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    assert!((protocol::epoch().elapsed().as_millis() as u32).wrapping_sub(pc) < 500);
    until(|| {
        rx.try_iter().any(|(kind, b)| {
            if kind != soup::WebsocketDataType::Binary.into_glib() {
                return false;
            }
            let first = u32::from_le_bytes(b[..4].try_into().unwrap());
            assert!(pc.abs_diff(first) < 500);
            true
        })
    })
    .await;
    let (early, early_rx) = open(&rejoin).await;
    assert_eq!(reply(state, &early_rx).await, protocol::PAIR_BUSY);
    early.close(1000, None);
    page.close(1000, None);
    until(|| {
        let _ = poll(state);
        state.borrow().pairs.is_empty() && state.borrow().active.is_empty()
    })
    .await;
    let (restored, restored_rx) = open(&rejoin).await;
    let new_id = reply(state, &restored_rx).await;
    let new_id = new_id.strip_prefix("paired:").unwrap();
    assert_ne!(id, new_id);
    assert_eq!(state.borrow().devices()[0].label, "Desk");
    restored.send_text("mixer");
    assert!(reply(state, &restored_rx).await.starts_with("mix:0:37:"));
    let (replay, replay_rx) = open(&rejoin).await;
    assert_eq!(reply(state, &replay_rx).await, protocol::LOST_PAIR);
    replay.close(1000, None);
    restored.send_text("reconnect");
    let next = reply(state, &restored_rx).await;
    let retry = format!("rejoin:{}", next.strip_prefix("reconnect:").unwrap());
    let (active, active_rx) = open(&format!("listen:{new_id}:resume:sync:pcm")).await;
    fresh_audio(state, &active, &active_rx, "pcm").await;
    super::stop(state, StopReason::Desktop);
    restored.close(1000, None);
    until(|| {
        let _ = poll(state);
        state.borrow().pairs.is_empty() && state.borrow().active.is_empty()
    })
    .await;
    let (blocked, blocked_rx) = open(&retry).await;
    assert_eq!(reply(state, &blocked_rx).await, protocol::LOST_PAIR);
    blocked.close(1000, None);
    assert_eq!(output(), "isolated_test_output");
    a.to_owned()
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
    // Size the QR pane as it appears in the app without exposing a live link.
    let window = ui::build(
        origin,
        &ui::pairing_code(ui::PREVIEW_LINK).unwrap(),
        &native,
        &priority,
        state.clone(),
    )
    .unwrap();
    let stop_button = find_button(window.upcast_ref(), "stop-stream").unwrap();
    let menu = native.ancestor(gtk::Popover::static_type()).unwrap();
    assert_eq!(menu.widget_name(), "settings-menu");
    assert!(find_button(&menu, "firewall-setup").is_some());
    let logo = find_widget(&menu, "shortcuts-icon").unwrap();
    assert!(logo.is::<gtk::DrawingArea>());
    assert_eq!(logo.width_request(), 16);
    let sharing = find_widget(&menu, "share-now-playing")
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    assert_eq!(sharing.label().as_deref(), Some(crate::now::LABEL));
    assert!(sharing.is_active() && state.borrow().sharing.enabled());
    sharing.set_active(false);
    assert!(!state.borrow().sharing.enabled());
    let mut labels = Vec::new();
    menu_labels(&menu, &mut labels);
    assert_eq!(
        labels
            .iter()
            .filter(|s| s.as_str() == "Set up firewall…")
            .count(),
        1
    );
    assert!(labels.ends_with(&[
        "Desktop shortcuts…".into(),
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
    assert_eq!(
        find_widget(&menu, "wifi-priority").as_ref(),
        Some(priority.upcast_ref())
    );
    assert!(find_widget(window.upcast_ref(), "wifi-priority").is_none());
    assert_eq!(window.title().as_deref(), Some("AnySpeaker"));
    assert_eq!(stop_button.label().as_deref(), Some("Stop"));
    window.show_all();
    assert!(!stop_button.get_visible());
    window.hide();
    let server = serve(
        origin,
        std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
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
            .register_object("/StatusNotifierWatcher", &info.lookup_interface(watcher).unwrap())
            .method_call(move |_, _, _, _, _, args, invocation| {
                let _ = tx.send(args.child_get(0));
                invocation.return_value(None);
            })
            .build()
            .unwrap();
        let owner = gio::bus_own_name_on_connection(
            &bus,
            watcher,
            gio::BusNameOwnerFlags::NONE,
            |_, _| {},
            |_, _| {},
        );
        assert!(!indicator_visible(&bus).await);
        assert!(!gio::spawn_blocking(|| crate::activate_running_window(None)).await.unwrap());
        let icon = ui::indicator(&window).unwrap();
        until(|| registered.try_recv().is_ok_and(|name| name == indicator::NAME)).await;
        assert!(indicator_visible(&bus).await);
        assert!(!window.is_visible());
        activate_indicator(&bus).await;
        assert!(window.is_visible());
        window.hide();
        assert_eq!(state.borrow().status(), "idle");
        // Never run media commands against the user's actual desktop.
        let names: Vec<String> = bus.call_future(
            Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", "org.freedesktop.DBus",
            "ListNames", None, None, gio::DBusCallFlags::NONE, 2000,
        ).await.unwrap().child_get(0);
        assert!(!names.iter().any(|name| name.starts_with("org.mpris.MediaPlayer2.")));
        let (media_owner, media_object, calls) = crate::remote::mock(&bus);
        let mut media_service = Some((media_owner, media_object));
        let expired = paired_listeners(&state, &stop_button, &window, &calls, async || {
            connect().await.unwrap()
        }).await;
        let modes = ["eq:video:music", "pcm", "pcm24", "pcm24", "flac", "flac", "video:ima", "ima"];
        for (index, mode) in modes.iter().enumerate() {
            // Exercise the app's launch default before testing both capture paths.
            if index != 0 {
                native.set_active(index % 2 == 0);
                priority.set_active(index % 2 == 0);
            }
            let socket = connect().await.unwrap();
            let rx = subscribe(&socket);
            if index == 0 {
                socket.send_text("media:previous");
                socket.send_text("volume:0");
            }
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
                let active=session.active.first().unwrap();
                assert_eq!(active.network.priority,priority.is_active());
                assert!(active.network.latest.is_some());
                assert_eq!(active.volume.get(), 100);
            }
            assert!(output().starts_with("anyspeaker_"));
            assert_eq!(
                state.borrow().active.first().unwrap().native,
                native.is_active()
            );
            assert!(registered.try_recv().is_err());
            assert!(indicator_visible(&bus).await);
            assert!(!state.borrow().stopped_by_pc);
            until(|| stop_button.get_visible()).await;
            assert!(stop_button.is_sensitive());
            assert!(!native.is_sensitive());
            assert!(!priority.is_sensitive());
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
                let icon_name = if crate::is_flatpak() {
                    crate::FLATPAK_ID
                } else if std::env::var_os("APPIMAGE").is_some() {
                    "io.github.hend013.AnySpeaker.AppImage"
                } else {
                    "anyspeaker"
                };
                assert_eq!(properties["IconName"].str(), Some(icon_name));
                assert_eq!(properties["ToolTip"].child_get::<String>(0), icon_name);
                assert_eq!(properties["IconPixmap"].n_children(), 1);
                assert_eq!(properties["ItemIsMenu"].get(), Some(false));
                let rx_for_player = rx;
                let other = connect().await.unwrap();
                let rx = subscribe(&other);
                other.send_text("diag:on");
                other.send_text(&report);
                other.send_text("media:next");
                other.send_text("volume:0");
                other.send_text(&format!("listen:{expired}:pcm"));
                assert_eq!(reply(&state, &rx).await, protocol::LOST_PAIR);
                other.close(1000, None);
                assert!(state.borrow().active.first().unwrap().sharing.is_none());
                assert!(!log.exists());
                assert_eq!(state.borrow().active.first().unwrap().volume.get(), 100);
                assert!(calls.try_recv().is_err());
                socket.send_text("volume:35");
                until(|| rx_for_player.try_iter().any(|(_, b)| b == b"volume:35")).await;
                socket.send_text("volume:101");
                socket.send_text("volume:-1");
                socket.send_text("media:quit");
                for (request, method, playing) in [
                    ("media:pause", "Pause", false),
                    ("media:play", "Play", true),
                    ("media:previous", "Previous", true),
                    ("media:next", "Next", true),
                    ("media:play-pause", "PlayPause", false),
                ] {
                    glib::timeout_future(Duration::from_millis(100)).await;
                    let status = media_reply(&state, &socket, &rx_for_player, request).await;
                    assert_eq!(status["available"], true, "{status}");
                    assert_eq!(status["playing"], playing, "{status}");
                    assert_eq!(calls.try_recv().unwrap(), method);
                }
                assert_eq!(state.borrow().active.first().unwrap().volume.get(), 35);
                assert!(output().starts_with("anyspeaker_"));
                // Pausing desktop media must leave the audio stream alive.
                until(|| rx_for_player.try_iter().any(|(k, _)| k == soup::WebsocketDataType::Binary.into_glib())).await;
                socket.send_text("diag:on");
                glib::timeout_future(Duration::from_millis(100)).await;
                socket.send_text(&report);
                socket.send_text(&report); // immediate duplicate should be rate limited
                until(|| rx_for_player.try_iter().any(|(_, b)| b == b"diag:saved")).await;
                until(|| logs.is_sensitive()).await;
                let line = std::fs::read_to_string(&log).unwrap();
                let record: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(record["codec"], "music");
                assert!(record["stages"]["capture_interval_max_us"].as_u64().unwrap() > 0);
                assert!(record["stages"]["encode_max_us"].as_u64().unwrap() > 0);
                assert!(record["stages"]["dispatch_max_us"].is_u64());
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
                assert!(state.borrow().active.first().unwrap().sharing.is_none());
                // Simulate another launcher while GTK serves the original player.
                // Run the blocking call outside the D-Bus dispatch thread.
                assert!(!window.is_visible());
                assert!(gio::spawn_blocking(|| crate::activate_running_window(Some("test_TIME0")))
                    .await.unwrap());
                assert!(window.is_visible());
                let spectrum = find_widget(window.upcast_ref(), "spectrum").unwrap();
                until(|| spectrum.is_mapped() && spectrum.allocated_height() >= 100).await;
                window.hide();
                let _ = poll(&state);
                assert!(!state.borrow().stopped_by_pc);
                assert!(state.borrow().active.first().unwrap().sender.is_some());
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
                until(|| state.borrow().active.first().unwrap().flow.congested()).await;
                glib::timeout_future(Duration::from_millis(100)).await;
                let mut last = None;
                let mut requests=0;
                {
                    let mut session=state.borrow_mut();
                    let (publish, levels)=tokio::sync::watch::channel([0;40]);
                    let live=std::mem::replace(&mut session.active[0].levels, levels);
                    // Several updates can arrive before either UI samples the
                    // latest one. Drawing locally must leave it fresh for the phone.
                    publish.send([10;40]).unwrap();
                    publish.send([90;40]).unwrap();
                    assert_eq!(session.levels(), [90;40]);
                    let active=&mut session.active[0];
                    assert!(active.flow.under_pressure());
                    assert!(active.levels.has_changed().unwrap());
                    assert!(active.visualiser().is_none());
                    assert!(!active.levels.has_changed().unwrap());
                    active.levels=live;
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
                state.borrow_mut().active.first_mut().unwrap().last =
                    Instant::now() - Duration::from_secs(10);
            } else if *mode == "pcm24" {
                // A signal below one 16-bit step must survive the actual
                // virtual sink, monitor, spectrum and WebSocket path.
                let tone = gst::parse::launch(&format!(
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
                let status = media_reply(&state, &socket, &rx, "media:next").await;
                assert_eq!(status["available"], false);
                socket.send_text("ping:789");
                until(|| rx.try_iter().any(|(_, b)| b == b"pong:789")).await;
                let number = state.borrow().devices()[0].number;
                find_button(window.upcast_ref(), &format!("disconnect-device-{number}"))
                    .unwrap().emit_clicked();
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
                assert!(!state.borrow().active.is_empty());
            }
            let mut polls = 0;
            until(|| {
                polls += 1;
                let _ = poll(&state);
                state.borrow().active.is_empty()
            })
            .await;
            assert!(indicator_visible(&bus).await);
            // Stop disappears before the route is ready for capture changes.
            until(|| native.is_sensitive()).await;
            assert!(priority.is_sensitive());
            assert!(!stop_button.get_visible());
            if index == 0 || index == 4 {
                // A phone that missed the stop message must not restart audio.
                let retry = connect().await.unwrap();
                let (tx, rx) = mpsc::channel();
                retry.connect_message(move |_, _, b| {
                    let _ = tx.send(b.to_vec());
                });
                retry.send_text("media:play");
                retry.send_text("volume:10");
                retry.send_text(&format!("resume:gain:10:{mode}"));
                until(|| rx.try_recv().is_ok_and(|b| b == b"stopped")).await;
                assert!(state.borrow().active.is_empty());
                assert!(calls.try_recv().is_err());
                if index == 0 {
                    let (media_owner, media_object) = media_service.take().unwrap();
                    gio::bus_unown_name(media_owner);
                    for id in media_object { bus.unregister_object(id).unwrap(); }
                }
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
