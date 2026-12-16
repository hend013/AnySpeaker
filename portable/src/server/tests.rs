use super::*;
use futures_util::{SinkExt, StreamExt};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message as Msg},
    MaybeTlsStream, WebSocketStream,
};

type Client = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

fn tones(mut input: capture::Input, stop: &AtomicBool, _: capture::Options) -> Result<()> {
    let mut i = 0;
    while !stop.load(Ordering::Acquire) {
        input.push(std::array::from_fn(|channel| {
            let hz = [440., 1200.][channel % 2];
            (std::f32::consts::TAU * (i + channel / 2) as f32 * hz / 48000.).sin() * 0.5
        }))?;
        i += 480;
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

async fn open(
    url: &str,
    origin: &str,
    protocol: &str,
) -> std::result::Result<Client, tokio_tungstenite::tungstenite::Error> {
    let mut req = url.into_client_request()?;
    req.headers_mut().insert("Origin", origin.parse().unwrap());
    req.headers_mut()
        .insert("Sec-WebSocket-Protocol", protocol.parse().unwrap());
    connect_async(req).await.map(|p| p.0)
}

async fn listener(link: &str, mode: &str) -> Client {
    let origin = link.rsplit_once('/').unwrap().0.rsplit_once('/').unwrap().0;
    let endpoint = format!(
        "{}-stream",
        link.split("/?").next().unwrap().replacen("http:", "ws:", 1)
    );
    let mut ws = open(&endpoint, origin, WS_PROTOCOL).await.unwrap();
    ws.send(Msg::Text(mode.to_string().into())).await.unwrap();
    ws
}

async fn next(ws: &mut Client) -> Msg {
    timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

async fn expect(ws: &mut Client, expected: &str) {
    for _ in 0..50 {
        let msg = next(ws).await;
        if msg == Msg::Text(expected.to_string().into()) {
            return;
        }
    }
    panic!("Missing {expected}");
}

// The synthetic PCM tone peaks at half-scale before stream gain.
async fn hear(ws: &mut Client, level: u16) {
    for _ in 0..50 {
        if let Msg::Binary(packet) = next(ws).await {
            let peak = packet[20..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&b| i16::from_le_bytes(b).unsigned_abs())
                .max()
                .unwrap();
            if peak.abs_diff(level) <= 1 {
                return;
            }
        }
    }
    panic!("Expected a PCM peak of {level}");
}

async fn paired(link: &str) -> (Client, String) {
    let mut socket = listener(link, "pair").await;
    let reply = next(&mut socket).await;
    let token = reply.to_text().unwrap().strip_prefix("paired:").unwrap();
    assert_eq!(token.len(), 32);
    (socket, token.into())
}

async fn counts(control: &Control, paired: usize, streaming: usize) {
    counts_with_pending(control, paired, streaming, 0).await;
}

async fn counts_with_pending(
    control: &Control,
    paired: usize,
    streaming: usize,
    connecting: usize,
) {
    timeout(Duration::from_secs(2), async {
        loop {
            let snapshot = control.snapshot();
            if (snapshot.paired, snapshot.streaming, snapshot.connecting)
                == (paired, streaming, connecting)
                && control.sessions.lock().unwrap().listeners.len() == streaming + connecting
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("Unexpected device counts");
}

async fn idle(control: &Control) {
    for _ in 0..200 {
        if control.snapshot().playing.is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Audio capture did not stop");
}

async fn create(capture: capture::Recorder) -> (Control, String) {
    let control = Control::new();
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let link = launch(socket, control.clone(), capture, player_page).unwrap();
    (control, link)
}

async fn switching(control: &Control) {
    timeout(Duration::from_secs(2), async {
        while !control.sessions.lock().unwrap().listeners.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let snapshot = control.snapshot();
    assert_eq!((snapshot.streaming, snapshot.connecting), (0, 1));
    assert!(snapshot.playing.is_some());
    assert!(!control.configure(Preferences::default()));
}

async fn switch(page: &mut Client) {
    page.send(Msg::Text("switch".into())).await.unwrap();
    expect(page, "switch:ready").await;
}

#[tokio::test]
async fn preset_switch_keeps_one_recorder_through_an_unanswered_offer() {
    str0m::crypto::from_feature_flags().install_process_default();
    static STARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let (control, link) = create(|input, stop, options| {
        STARTS.fetch_add(1, Ordering::Relaxed);
        tones(input, stop, options)
    })
    .await;
    let (mut phone, token) = paired(&link).await;
    let (mut tablet, _) = paired(&link).await;
    switch(&mut phone).await;
    assert!(control.configure(Preferences::default()));
    let mut stream = listener(&link, &format!("listen:{token}:gain:50:pcm")).await;
    hear(&mut stream, 8192).await;
    // An idle pairing cannot hold another listener's route.
    switch(&mut tablet).await;
    assert_eq!(control.sessions.lock().unwrap().holds, 0);
    switch(&mut phone).await;
    switch(&mut phone).await;
    assert_eq!(control.sessions.lock().unwrap().holds, 1);
    stream.close(None).await.unwrap();
    switching(&control).await;
    let mut rtc = listener(&link, &format!("listen:{token}:resume:rtc")).await;
    assert!(next(&mut rtc).await.to_text().unwrap().starts_with("v=0"));
    tokio::time::sleep(Duration::from_millis(120)).await;
    rtc.close(None).await.unwrap();
    switching(&control).await;
    let mut resumed = listener(&link, &format!("listen:{token}:resume:eq:pcm")).await;
    assert!(matches!(next(&mut resumed).await, Msg::Binary(_)));
    phone.send(Msg::Text("mixer".into())).await.unwrap();
    expect(&mut phone, "mix:0:50:100").await;
    assert_eq!(STARTS.load(Ordering::Relaxed), 1);
    resumed.close(None).await.unwrap();
    idle(&control).await;
    assert!(control.configure(Preferences::default()));
}

#[tokio::test]
async fn unfinished_preset_switch_releases_capture() {
    for reason in ["cancel", "stop", "disconnect", "lost", "timeout"] {
        let (control, link) = create(tones).await;
        let (mut phone, token) = paired(&link).await;
        let mut stream = listener(&link, &format!("listen:{token}:pcm")).await;
        hear(&mut stream, 16384).await;
        switch(&mut phone).await;
        stream.close(None).await.unwrap();
        switching(&control).await;
        match reason {
            "cancel" => phone.send(Msg::Text("switch:cancel".into())).await.unwrap(),
            "stop" => {
                control.stop(false);
                let mut retry = listener(&link, &format!("listen:{token}:resume:pcm")).await;
                expect(&mut retry, "stopped").await;
            }
            "disconnect" => control.disconnect(1),
            "lost" => phone.close(None).await.unwrap(),
            _ => tokio::time::sleep(protocol::SWITCH_TIMEOUT).await,
        }
        idle(&control).await;
        assert!(control.configure(Preferences::default()));
    }
}

#[tokio::test]
async fn stop_wakes_the_last_recorder_even_if_no_more_audio_arrives() {
    let (control, link) = create(|mut input, stop, _| {
        input.push([0.5; 960])?;
        let start = std::time::Instant::now();
        while !stop.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(5) {
            std::thread::park_timeout(Duration::from_secs(5));
        }
        Ok(())
    })
    .await;
    let mut ws = listener(&link, "pcm").await;
    hear(&mut ws, 16384).await;
    control.stop(false);
    expect(&mut ws, "stopped").await;
    idle(&control).await;
}

#[tokio::test]
async fn private_session_and_desktop_stop() {
    let (control, link) = create(tones).await;
    let (_, other) = create(tones).await;
    assert_ne!(link.split('/').nth(3), other.split('/').nth(3));
    let origin = link.rsplit_once('/').unwrap().0.rsplit_once('/').unwrap().0;
    let endpoint = format!(
        "{}-stream",
        link.split("/?").next().unwrap().replacen("http:", "ws:", 1)
    );
    assert!(open(&endpoint, "http://wrong.invalid", WS_PROTOCOL)
        .await
        .is_err());
    assert!(open(&endpoint, origin, "wrong-protocol").await.is_err());
    assert!(open(&format!("{endpoint}-wrong"), origin, WS_PROTOCOL)
        .await
        .is_err());
    assert!(start(Ipv4Addr::UNSPECIFIED, control.clone()).await.is_err());
    let mut settings = control.snapshot().preferences;
    assert!(settings.priority);
    settings.priority = false;
    assert!(control.configure(settings));
    let mut first = listener(&link, "eq:video:music").await;
    let Msg::Binary(data) = next(&mut first).await else {
        panic!("Expected Opus")
    };
    assert_eq!(data.len(), 24 + 240);
    assert!(!control.configure(Preferences::default()));
    assert!(!control.snapshot().priority_active);
    timeout(Duration::from_secs(1), async {
        while control.snapshot().tcp.is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("Missing live TCP measurements");
    first.send(Msg::Text("ping:123".into())).await.unwrap();
    expect(&mut first, "pong:123").await;
    let mut second = listener(&link, "pcm").await;
    hear(&mut second, 16384).await;
    counts(&control, 2, 2).await;
    control.stop(false);
    expect(&mut first, "stopped").await;
    expect(&mut second, "stopped").await;
    assert!(
        matches!(next(&mut first).await,Msg::Close(Some(frame)) if u16::from(frame.code)==4001)
    );
    idle(&control).await;
    assert!(control.snapshot().tcp.is_none());
    assert!(control.configure(Preferences::default()));
    let mut retry = listener(&link, "resume:music").await;
    expect(&mut retry, "stopped").await;
    let mut fresh = listener(&link, "pcm24").await;
    assert!(matches!(next(&mut fresh).await,Msg::Binary(data) if data.len()==20+6*480));
    fresh.close(None).await.unwrap();
    idle(&control).await;
}

async fn reconnect_ticket(ws: &mut Client) -> String {
    ws.send(Msg::Text("reconnect".into())).await.unwrap();
    let reply = next(ws).await;
    let key = reply.to_text().unwrap().strip_prefix("reconnect:").unwrap();
    assert_eq!(key.len(), 32);
    format!("rejoin:{key}")
}

#[tokio::test]
async fn recovery_preserves_levels_but_never_reopens_a_stopped_device() {
    let (control, link) = create(tones).await;
    let (mut phone, token) = paired(&link).await;
    let ticket = reconnect_ticket(&mut phone).await;
    let mut too_soon = listener(&link, &ticket).await;
    expect(&mut too_soon, protocol::PAIR_BUSY).await;
    phone.send(Msg::Text("name:Desk".into())).await.unwrap();
    expect(&mut phone, "named:Desk").await;
    phone.send(Msg::Text("mixer".into())).await.unwrap();
    expect(&mut phone, "mix:0:100:100").await;
    phone.send(Msg::Text("level:7:50".into())).await.unwrap();
    expect(&mut phone, "mix:7:50:100").await;
    let mut active = listener(&link, &format!("listen:{token}:pcm")).await;
    hear(&mut active, 8192).await;
    phone.close(None).await.unwrap();
    counts(&control, 0, 0).await;
    let mut stale = listener(&link, &format!("listen:{token}:resume:pcm")).await;
    expect(&mut stale, protocol::LOST_PAIR).await;

    let mut again = listener(&link, &ticket).await;
    let reply = next(&mut again).await;
    let replacement = reply.to_text().unwrap().strip_prefix("paired:").unwrap();
    assert_ne!(replacement, token);
    let mut replay = listener(&link, &ticket).await;
    expect(&mut replay, protocol::LOST_PAIR).await;
    assert_eq!(control.snapshot().devices[0].label, "Desk");
    again.send(Msg::Text("mixer".into())).await.unwrap();
    expect(&mut again, "mix:0:50:100").await;
    let mut resumed = listener(&link, &format!("listen:{replacement}:resume:pcm")).await;
    hear(&mut resumed, 8192).await;
    let next_key = reconnect_ticket(&mut again).await;
    again.close(None).await.unwrap();
    counts(&control, 0, 0).await;
    control.stop(false);
    let mut blocked = listener(&link, &next_key).await;
    expect(&mut blocked, protocol::LOST_PAIR).await;

    let (mut manually_paired, _) = paired(&link).await;
    let revoked = reconnect_ticket(&mut manually_paired).await;
    control.disconnect(control.snapshot().devices[0].number);
    disconnected(&mut manually_paired).await;
    let mut blocked = listener(&link, &revoked).await;
    expect(&mut blocked, protocol::LOST_PAIR).await;
    counts(&control, 0, 0).await;
}

#[tokio::test]
async fn sync_pcm_uses_one_recorder_and_shared_first_sample_timestamps() {
    static STARTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let (control, link) = create(|input, stop, options| {
        STARTS.fetch_add(1, Ordering::Relaxed);
        tones(input, stop, options)
    })
    .await;
    let mut left = listener(&link, "sync:pcm").await;
    hear(&mut left, 16384).await;
    let mut right = listener(&link, "gain:50:sync:pcm").await;
    right.send(Msg::Text("clock:42".into())).await.unwrap();
    let reply_ms = loop {
        if let Msg::Text(msg) = next(&mut right).await {
            if let Some(stamp) = msg.strip_prefix("clock:42:") {
                break stamp.parse::<u32>().unwrap();
            }
        }
    };
    assert!(reply_ms <= protocol::epoch().elapsed().as_millis() as u32);
    async fn read(ws: &mut Client) -> (u32, Vec<u8>) {
        loop {
            if let Msg::Binary(bytes) = next(ws).await {
                assert_eq!(bytes.len(), 20 + 480 * 4);
                return (
                    u32::from_le_bytes(bytes[..4].try_into().unwrap()),
                    bytes[20..].to_vec(),
                );
            }
        }
    }
    let (stamp, quieter) = read(&mut right).await;
    let original = loop {
        let (ts, samples) = read(&mut left).await;
        assert!(ts <= stamp);
        if ts == stamp {
            break samples;
        }
    };
    for (a, b) in original
        .as_chunks::<2>()
        .0
        .iter()
        .zip(quieter.as_chunks::<2>().0)
    {
        assert!(i16::from_le_bytes(*a).abs_diff(2 * i16::from_le_bytes(*b)) <= 1);
    }
    assert_eq!(STARTS.load(Ordering::Relaxed), 1);
    right.close(None).await.unwrap();
    counts(&control, 1, 1).await;
    hear(&mut left, 16384).await;
    control.stop(false);
    idle(&control).await;
}

#[tokio::test]
async fn live_pairing_keeps_devices_independent() {
    let (control, link) = create(tones).await;
    let (mut phone, a) = paired(&link).await;
    let (_tablet, b) = paired(&link).await;
    assert_ne!(a, b);
    phone.send(Msg::Text("volume:0".into())).await.unwrap();
    phone.send(Msg::Text("ping:33".into())).await.unwrap();
    assert_eq!(next(&mut phone).await, Msg::Text("pong:33".into()));
    counts(&control, 2, 0).await;
    assert!(control.configure(Preferences::default()));

    let mut first = listener(&link, &format!("listen:{a}:gain:50:pcm")).await;
    let mut second = listener(&link, &format!("listen:{b}:pcm")).await;
    hear(&mut first, 8192).await;
    hear(&mut second, 16384).await;
    counts(&control, 2, 2).await;
    let mut duplicate = listener(&link, &format!("listen:{a}:pcm")).await;
    expect(&mut duplicate, protocol::PAIR_BUSY).await;

    first.send(Msg::Text("volume:0".into())).await.unwrap();
    expect(&mut first, "volume:0").await;
    hear(&mut first, 0).await;
    second.send(Msg::Text("ping:5".into())).await.unwrap();
    expect(&mut second, "pong:5").await;
    hear(&mut second, 16384).await;
    first.close(None).await.unwrap();
    counts(&control, 2, 1).await;
    assert!(!control.configure(Preferences::default()));
    let mut first = listener(&link, &format!("listen:{a}:pcm")).await;
    hear(&mut first, 0).await;

    // Stop from the PC is final for automatic retries on both pages.
    control.stop(false);
    expect(&mut first, "stopped").await;
    expect(&mut second, "stopped").await;
    counts(&control, 2, 0).await;
    let mut first = listener(&link, &format!("listen:{a}:pcm")).await;
    hear(&mut first, 0).await;
    let mut retry = listener(&link, &format!("listen:{b}:resume:pcm")).await;
    expect(&mut retry, "stopped").await;
    let mut second = listener(&link, &format!("listen:{b}:pcm")).await;
    hear(&mut second, 16384).await;

    // A lost pairing invalidates only that device, including its active stream.
    phone.close(None).await.unwrap();
    expect(&mut first, protocol::LOST_PAIR).await;
    counts(&control, 1, 1).await;
    let mut stale = listener(&link, &format!("listen:{a}:pcm")).await;
    expect(&mut stale, protocol::LOST_PAIR).await;
    second.send(Msg::Text("ping:6".into())).await.unwrap();
    expect(&mut second, "pong:6").await;
    hear(&mut second, 16384).await;
    second.close(None).await.unwrap();
    counts(&control, 1, 0).await;
}

async fn disconnected(ws: &mut Client) {
    for _ in 0..50 {
        if let Msg::Close(Some(frame)) = next(ws).await {
            assert_eq!(u16::from(frame.code), protocol::DISCONNECTED);
            assert_eq!(frame.reason, protocol::DISCONNECT_REASON);
            return;
        }
    }
    panic!("The PC did not disconnect this socket");
}

#[tokio::test]
async fn desktop_disconnect_revokes_one_pair_and_its_stream() {
    let (control, link) = create(tones).await;
    let (mut phone, a) = paired(&link).await;
    let (mut tablet, b) = paired(&link).await;
    let (mut idle, c) = paired(&link).await;
    for page in [&mut phone, &mut tablet, &mut idle] {
        page.send(Msg::Text("name:Kitchen".into())).await.unwrap();
        expect(page, "named:Kitchen").await;
    }
    let mut first = listener(&link, &format!("listen:{a}:pcm")).await;
    let mut second = listener(&link, &format!("listen:{b}:pcm")).await;
    hear(&mut first, 16384).await;
    hear(&mut second, 16384).await;
    let devices = control.snapshot().devices;
    assert!(devices.iter().all(|device| device.remote.is_loopback()));
    control.disconnect(devices[2].number);
    disconnected(&mut idle).await;
    counts(&control, 2, 2).await;
    control.disconnect(devices[0].number);
    disconnected(&mut phone).await;
    disconnected(&mut first).await;
    counts(&control, 1, 1).await;
    for token in [a, c] {
        let mut stale = listener(&link, &format!("listen:{token}:resume:pcm")).await;
        expect(&mut stale, protocol::LOST_PAIR).await;
    }
    let (mut newer, _) = paired(&link).await;
    control.disconnect(devices[0].number);
    for page in [&mut newer, &mut tablet, &mut second] {
        page.send(Msg::Text("ping:7".into())).await.unwrap();
        expect(page, "pong:7").await;
    }
    hear(&mut second, 16384).await;
    control.disconnect(devices[1].number);
    disconnected(&mut tablet).await;
    disconnected(&mut second).await;
    counts(&control, 1, 0).await;
    assert_eq!(control.snapshot().error, None);
}

#[tokio::test]
async fn desktop_disconnect_stops_only_the_selected_legacy_stream() {
    let (control, link) = create(tones).await;
    let mut first = listener(&link, "pcm").await;
    hear(&mut first, 16384).await;
    let mut second = listener(&link, "pcm").await;
    hear(&mut second, 16384).await;
    control.disconnect(control.snapshot().devices[1].number);
    expect(&mut second, "stopped").await;
    assert!(
        matches!(next(&mut second).await, Msg::Close(Some(frame)) if u16::from(frame.code) == 4001)
    );
    counts(&control, 1, 1).await;
    expect(&mut listener(&link, "resume:pcm").await, "stopped").await;
    first.send(Msg::Text("ping:2".into())).await.unwrap();
    expect(&mut first, "pong:2").await;
    hear(&mut first, 16384).await;
    let mut fresh = listener(&link, "pcm").await;
    hear(&mut fresh, 16384).await;
}

#[tokio::test]
async fn legacy_mixer_edits_only_the_requesting_listener() {
    let (control, link) = create(tones).await;
    let (mut phone, a) = paired(&link).await;
    let (mut tablet, b) = paired(&link).await;
    let idle = control.snapshot();
    assert_eq!(idle.devices[0].label, "Device 1");
    assert_eq!(idle.devices[1].label, "Device 2");
    assert!(idle.devices.iter().all(|d| !d.streaming));
    for page in [&mut phone, &mut tablet] {
        page.send(Msg::Text("name:  Living   room ".into()))
            .await
            .unwrap();
        expect(page, "named:Living room").await;
        page.send(Msg::Text("mixer".into())).await.unwrap();
    }
    expect(&mut phone, "mix:0:100:100").await;
    expect(&mut tablet, "mix:0:100:100").await;
    phone.send(Msg::Text("level:1:50".into())).await.unwrap();
    expect(&mut phone, "mix:1:50:100").await;
    let mut first = listener(&link, &format!("listen:{a}:pcm")).await;
    let mut second = listener(&link, &format!("listen:{b}:pcm")).await;
    hear(&mut first, 8192).await;
    hear(&mut second, 16384).await;
    let live = control.snapshot();
    assert!(live
        .devices
        .iter()
        .all(|d| d.streaming && d.label == "Living room"));
    assert_ne!(live.devices[0].number, live.devices[1].number);
    tablet.send(Msg::Text("level:1:75".into())).await.unwrap();
    expect(&mut tablet, "mix:1:75:100").await;
    hear(&mut first, 8192).await;
    hear(&mut second, 12288).await;
    phone.send(Msg::Text("level:2:25".into())).await.unwrap();
    expect(&mut phone, "mix:2:25:100").await;
    hear(&mut first, 4096).await;
    phone.send(Msg::Text("master:3:0".into())).await.unwrap();
    expect(&mut phone, "mix:3:25:100").await;
    tablet.send(Msg::Text("ping:1".into())).await.unwrap();
    assert_eq!(next(&mut tablet).await.to_text().unwrap(), "pong:1");
    hear(&mut first, 4096).await;
    hear(&mut second, 12288).await;
    control.stop(false);
    expect(&mut first, "stopped").await;
    expect(&mut second, "stopped").await;
    counts(&control, 2, 0).await;
    let stopped = control.snapshot();
    assert!(!stopped.devices[0].streaming);
    assert_eq!(stopped.devices[0].label, "Living room");
    phone.send(Msg::Text("master:4:80".into())).await.unwrap();
    expect(&mut phone, "mix:4:25:100").await;
    let mut replay = listener(&link, &format!("listen:{a}:gain:100:pcm")).await;
    hear(&mut replay, 4096).await;
    replay.close(None).await.unwrap();
    phone.close(None).await.unwrap();
    counts(&control, 1, 0).await;
    let (mut new, _) = paired(&link).await;
    let current = control.snapshot();
    assert_eq!(current.devices[0].number, 2);
    assert_eq!(current.devices[1].label, "Device 3");
    new.send(Msg::Text("mixer".into())).await.unwrap();
    expect(&mut new, "mix:0:100:100").await;
}

#[tokio::test]
async fn browser_accent_follows_the_pc_without_restarting_playback() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (control, link) = create(tones).await;
    assert_eq!(control.browser_theme(), player::Theme::default());
    let mut preferences = appearance::Preferences {
        dark: Some(true),
        accent: Some([0, 9, 255]),
    };
    control.set_appearance(preferences);
    let address = crate::connection::address(&link).unwrap();
    let path = &link[format!("http://{address}").len()..];
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
    client.write_all(request.as_bytes()).await.unwrap();
    let mut page = String::new();
    client.read_to_string(&mut page).await.unwrap();
    assert!(page.contains(r##"data-accent="#0009ff""##));
    assert!(page.contains(r#"data-scheme="dark""#));

    let (mut phone, token) = paired(&link).await;
    let (mut accent_only, _) = paired(&link).await;
    let (mut legacy, _) = paired(&link).await;
    phone.send(Msg::Text("appearance".into())).await.unwrap();
    expect(&mut phone, "appearance:dark:#0009ff").await;
    accent_only.send(Msg::Text("theme".into())).await.unwrap();
    expect(&mut accent_only, "accent:#0009ff").await;
    let mut stream = listener(&link, &format!("listen:{token}:pcm")).await;
    hear(&mut stream, 16384).await;
    preferences.dark = Some(false);
    control.set_appearance(preferences);
    expect(&mut phone, "appearance:light:#0009ff").await;
    accent_only.send(Msg::Text("ping:7".into())).await.unwrap();
    assert_eq!(next(&mut accent_only).await, Msg::Text("pong:7".into()));
    preferences.accent = Some([0x33, 0x66, 0x99]);
    control.set_appearance(preferences);
    expect(&mut phone, "appearance:light:#336699").await;
    expect(&mut accent_only, "accent:#336699").await;
    control.set_appearance(appearance::Preferences::default());
    expect(&mut phone, "appearance:light:#f58243").await;
    expect(&mut accent_only, "accent:#f58243").await;
    control.set_system_dark(true);
    expect(&mut phone, "appearance:dark:#f58243").await;
    legacy.send(Msg::Text("ping:9".into())).await.unwrap();
    assert_eq!(next(&mut legacy).await, Msg::Text("pong:9".into()));
    stream.send(Msg::Text("ping:8".into())).await.unwrap();
    expect(&mut stream, "pong:8").await;
    hear(&mut stream, 16384).await;
    stream.close(None).await.unwrap();
    counts(&control, 3, 0).await;
}

#[tokio::test]
async fn slots_count_devices_instead_of_sockets() {
    let (control, link) = create(tones).await;
    let mut pairs = Vec::new();
    for _ in 0..protocol::MAX_DEVICES {
        pairs.push(paired(&link).await);
    }
    counts(&control, protocol::MAX_DEVICES, 0).await;
    for mode in ["pair", "pcm"] {
        expect(&mut listener(&link, mode).await, protocol::FULL).await;
    }
    let mut streams = Vec::new();
    for (_, token) in &pairs {
        streams.push(listener(&link, &format!("listen:{token}:pcm")).await);
    }
    for stream in &mut streams {
        hear(stream, 16384).await;
    }
    counts(&control, protocol::MAX_DEVICES, protocol::MAX_DEVICES).await;
    pairs.pop().unwrap().0.close(None).await.unwrap();
    expect(&mut streams.pop().unwrap(), protocol::LOST_PAIR).await;
    counts(&control, pairs.len(), streams.len()).await;
    let _new = paired(&link).await;
    control.stop(false);
    for stream in &mut streams {
        expect(stream, "stopped").await;
    }
    idle(&control).await;
}

#[test]
fn manual_play_during_restoration_only_reopens_its_own_retries() {
    let control = Control::new();
    let phone = protocol::pair_token();
    let tablet = protocol::pair_token();
    let remote = Ipv4Addr::LOCALHOST.into();
    {
        let mut state = control.sessions.lock().unwrap();
        state.add_device(phone.clone(), remote);
        state.add_device(tablet.clone(), remote);
        state
            .register(Some(&phone), "pcm", false, 100, remote)
            .unwrap();
    }
    control.stop(false);
    let mut state = control.sessions.lock().unwrap();
    assert_eq!(
        state
            .register(Some(&phone), "rtc", false, 100, remote)
            .unwrap_err(),
        "Error: Restoring PC audio."
    );
    state.listeners.clear();
    assert_eq!(
        state
            .register(Some(&tablet), "pcm", true, 100, remote)
            .unwrap_err(),
        "stopped"
    );
    assert!(state
        .register(Some(&phone), "rtc", true, 100, remote)
        .is_ok());
}

#[tokio::test]
#[ignore = "Waits for the nine-second heartbeat timeout"]
async fn idle_pairing_expires() {
    let (control, link) = create(tones).await;
    let (_pair, token) = paired(&link).await;
    counts(&control, 1, 0).await;
    tokio::time::sleep(Duration::from_secs(9)).await;
    counts(&control, 0, 0).await;
    expect(
        &mut listener(&link, &format!("listen:{token}:pcm")).await,
        protocol::LOST_PAIR,
    )
    .await;
}

#[tokio::test]
async fn volume_belongs_to_one_live_stream() {
    let (control, link) = create(tones).await;
    let mut first = listener(&link, "gain:50:pcm").await;
    hear(&mut first, 8192).await;
    // A second socket cannot claim the stream with a volume command.
    let mut other = listener(&link, "volume:0").await;
    assert!(matches!(
        timeout(Duration::from_secs(1), other.next()).await.unwrap(),
        None | Some(Err(_) | Ok(Msg::Close(_)))
    ));
    first.send(Msg::Text("volume:101".into())).await.unwrap();
    first.send(Msg::Text("ping:1".into())).await.unwrap();
    expect(&mut first, "pong:1").await;
    hear(&mut first, 8192).await;
    for (command, peak) in [("volume:0", 0), ("volume:25", 4096)] {
        first.send(Msg::Text(command.into())).await.unwrap();
        expect(&mut first, command).await;
        hear(&mut first, peak).await;
    }
    control.stop(false);
    expect(&mut first, "stopped").await;
    idle(&control).await;
    let mut retry = listener(&link, "resume:gain:0:pcm").await;
    expect(&mut retry, "stopped").await;
    let mut fresh = listener(&link, "pcm").await;
    hear(&mut fresh, 16384).await;
    fresh.close(None).await.unwrap();
    idle(&control).await;
}

#[tokio::test]
async fn rtc_offers_are_private_and_send_only() {
    str0m::crypto::from_feature_flags().install_process_default();
    static CAPTURED: AtomicBool = AtomicBool::new(false);
    let (control, link) = create(|pipeline, stop, options| {
        CAPTURED.store(true, Ordering::Release);
        tones(pipeline, stop, options)
    })
    .await;
    let (_phone, token) = paired(&link).await;
    control.stop(false);
    for mode in ["rtc", "rtc256", "rtc320"] {
        let mut ws = listener(&link, mode).await;
        let Msg::Text(sdp) = next(&mut ws).await else {
            panic!("Expected SDP")
        };
        let port = link.split('/').nth(2).unwrap().split(':').nth(1).unwrap();
        let check = |sdp: &str| {
            assert!(
                sdp.contains("m=audio")
                    && sdp.contains("a=sendonly")
                    && sdp.to_lowercase().contains("opus/48000/2")
            );
            let candidates: Vec<_> = sdp
                .lines()
                .filter(|line| line.starts_with("a=candidate:"))
                .collect();
            assert_eq!(candidates.len(), 1);
            let fields: Vec<_> = candidates[0].split_whitespace().collect();
            assert_eq!(fields[2].to_lowercase(), "udp");
            assert_eq!(fields[4], "127.0.0.1");
            assert_eq!(fields[5], port);
            assert!(!sdp.contains("m=video"));
        };
        check(&sdp);
        // Independent ICE credentials allow same-IP peers to share one
        // UDP port. Resyncing the first must leave the second registered.
        let mut second = listener(&link, &format!("listen:{token}:rtc")).await;
        let second_offer = next(&mut second).await;
        check(second_offer.to_text().unwrap());
        let username = |offer: &str| {
            offer
                .lines()
                .find(|line| line.starts_with("a=ice-ufrag:"))
                .unwrap()
                .to_string()
        };
        assert_ne!(username(&sdp), username(second_offer.to_text().unwrap()));
        counts_with_pending(&control, 2, 0, 2).await;
        assert!(control.snapshot().devices.iter().all(|d| !d.streaming));
        ws.send(Msg::Text("volume:30".into())).await.unwrap();
        expect(&mut ws, "volume:30").await;
        ws.send(Msg::Text("resync".into())).await.unwrap();
        // Neither offer was answered, so no spectrum should be queued.
        check(next(&mut ws).await.to_text().unwrap());
        ws.close(None).await.unwrap();
        counts_with_pending(&control, 1, 0, 1).await;
        second.send(Msg::Text("ping:3".into())).await.unwrap();
        expect(&mut second, "pong:3").await;
        control.stop(false);
        expect(&mut second, "stopped").await;
        counts(&control, 1, 0).await;
        assert!(!CAPTURED.load(Ordering::Acquire));
    }
}

#[tokio::test]
#[ignore = "Only inside tests/desktop.sh with isolated PipeWire"]
async fn portable_pipewire() {
    let tmp = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{tmp}/pulse/native")
    );
    let pactl = |args: &[&str]| {
        let output = std::process::Command::new("pactl")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    };
    const PC: &str = "isolated_test_output";
    const FULL: (u64, u64, bool) = (65536, 65536, false);
    let volume = |name: &str| {
        let sinks: Vec<serde_json::Value> =
            serde_json::from_str(&pactl(&["--format=json", "list", "sinks"])).unwrap();
        let sink = sinks.iter().find(|s| s["name"] == name).unwrap();
        let channel = |c: &str| sink["volume"][c]["value"].as_u64().unwrap();
        (
            channel("front-left"),
            channel("front-right"),
            sink["mute"].as_bool().unwrap(),
        )
    };
    // The original output stays muted with its own balance throughout.
    pactl(&["set-sink-volume", PC, "16384", "32768"]);
    pactl(&["set-sink-mute", PC, "1"]);
    let check_output = |name: &str| {
        assert_eq!(pactl(&["get-default-sink"]).trim(), name);
        assert_eq!(volume(PC), (16384, 32768, true));
        if name != PC {
            assert_eq!(volume(name), FULL);
        }
        let sinks = pactl(&["list", "short", "sinks"]);
        let id = sinks
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let id = fields.next()?;
                (fields.next()? == name).then_some(id)
            })
            .expect("Missing audio output");
        // The stream started before pairing must actually follow the route.
        let inputs = pactl(&["list", "short", "sink-inputs"]);
        assert_eq!(inputs.lines().count(), 1);
        assert_eq!(inputs.split_whitespace().nth(1), Some(id));
    };
    async fn hear_tone(ws: &mut Client) {
        // Allow for startup silence, then check the PCM after the 20-byte header.
        let mut heard_tone = false;
        for _ in 0..50 {
            if let Msg::Binary(packet) = next(ws).await {
                heard_tone = packet[20..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .any(|&s| i16::from_le_bytes(s).unsigned_abs() > 100);
                if heard_tone {
                    break;
                }
            }
        }
        assert!(heard_tone, "The listener received no audio");
    }
    check_output(PC);
    assert!(player_page(player::Theme::default()).contains("Paired successfully"));
    let (control, link) = create(capture::run).await;
    let temporary = format!("anyspeaker_{}", std::process::id());
    let mut cases = vec![(true, false), (false, false)];
    if !crate::is_flatpak() {
        cases.extend([(true, true), (false, true)]);
    }
    for (desktop_stop, direct) in cases {
        let mut prefs = Preferences::default();
        prefs.capture.direct = direct;
        assert!(control.configure(prefs));
        let (mut pair, token) = paired(&link).await;
        pair.send(Msg::Text("mixer".into())).await.unwrap();
        expect(&mut pair, "mix:0:100:100").await;
        check_output(PC);
        let mut ws = listener(&link, &format!("listen:{token}:pcm")).await;
        hear_tone(&mut ws).await;
        check_output(&temporary);
        // No other listener is present. Check the real default and the
        // existing application's output while both audio sockets are closed.
        switch(&mut pair).await;
        ws.close(None).await.unwrap();
        switching(&control).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        check_output(&temporary);
        ws = listener(&link, &format!("listen:{token}:resume:pcm")).await;
        hear_tone(&mut ws).await;
        check_output(&temporary);
        // tests/desktop.sh feeds a 512-peak tone. Legacy requests cannot
        // attenuate it, and external changes must be corrected on both paths.
        pair.send(Msg::Text("master:1:50".into())).await.unwrap();
        expect(&mut pair, "mix:1:100:100").await;
        hear(&mut ws, 512).await;
        pactl(&["set-sink-volume", &temporary, "50%", "25%"]);
        pactl(&["set-sink-mute", &temporary, "1"]);
        timeout(Duration::from_secs(2), async {
            while volume(&temporary) != FULL {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("The temporary output did not return to 100% unmuted");
        ws.send(Msg::Text("ping:1".into())).await.unwrap();
        expect(&mut ws, "pong:1").await;
        hear(&mut ws, 512).await;
        pair.send(Msg::Text("level:2:50".into())).await.unwrap();
        expect(&mut pair, "mix:2:50:100").await;
        hear(&mut ws, 256).await;
        pair.send(Msg::Text("level:3:100".into())).await.unwrap();
        expect(&mut pair, "mix:3:100:100").await;
        hear(&mut ws, 512).await;
        if desktop_stop && !direct {
            // The private session bus has no media players. A missing player
            // must not close the socket or interrupt the active audio route.
            ws.send(Msg::Text("media:status".into())).await.unwrap();
            let status = timeout(Duration::from_secs(2), async {
                loop {
                    if let Msg::Text(frame) = next(&mut ws).await {
                        if let Some(json) = frame.strip_prefix("media:") {
                            break serde_json::from_str::<serde_json::Value>(json).unwrap();
                        }
                    }
                }
            })
            .await
            .unwrap();
            assert_eq!(status["available"], false);
            ws.send(Msg::Text("volume:65".into())).await.unwrap();
            expect(&mut ws, "volume:65").await;
            let fixture = std::fs::read_to_string(format!("{tmp}/phone.json")).unwrap();
            let log = crate::directory().unwrap().join(crate::report::FILE);
            let len = || std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0);
            let before = len();
            let diag = Msg::Text(format!("diag:{fixture}").into());
            ws.send(diag.clone()).await.unwrap();
            ws.send(Msg::Text("ping:3".into())).await.unwrap();
            expect(&mut ws, "pong:3").await;
            assert_eq!(before, len());
            ws.send(Msg::Text("diag:on".into())).await.unwrap();
            ws.send(Msg::Text("ping:99".into())).await.unwrap();
            expect(&mut ws, "pong:99").await;
            for _ in 0..4 {
                hear_tone(&mut ws).await;
            }
            ws.send(diag).await.unwrap();
            expect(&mut ws, "diag:saved").await;
            let lines = std::fs::read_to_string(&log).unwrap();
            let record: serde_json::Value =
                serde_json::from_str(lines.lines().last().unwrap()).unwrap();
            assert!(record["tcp"]["samples"].as_u64().unwrap() > 0);
            assert_eq!(record["capture"], "PulseAudio");
            assert!(
                record["stages"]["capture_interval_max_us"]
                    .as_u64()
                    .unwrap()
                    > 0
            );
            assert!(record["stages"]["encode_max_us"].as_u64().unwrap() > 0);
            assert!(record["stages"]["dispatch_max_us"].as_u64().is_some());
            assert!(record["stages"]["skipped_packets"].as_u64().is_some());
            assert!(record.get("rtp").is_none());
            assert!(!lines.contains(&link));
        }
        let (_other, second) = paired(&link).await;
        let mut other = listener(&link, &format!("listen:{second}:pcm")).await;
        hear_tone(&mut other).await;
        counts(&control, 2, 2).await;
        check_output(&temporary);
        if desktop_stop {
            control.stop(false);
            expect(&mut ws, "stopped").await;
            expect(&mut other, "stopped").await;
        } else {
            ws.close(None).await.unwrap();
            counts(&control, 2, 1).await;
            check_output(&temporary);
            other.send(Msg::Text("ping:6".into())).await.unwrap();
            expect(&mut other, "pong:6").await;
            hear_tone(&mut other).await;
            other.close(None).await.unwrap();
        }
        counts(&control, 2, 0).await;
        assert_eq!(control.snapshot().error, None);
        check_output(PC);
        if desktop_stop {
            // Stop preserved both pairings. Disconnect the only playing page
            // after a manual restart and restore the route even with one idle.
            let mut resumed = listener(&link, &format!("listen:{token}:pcm")).await;
            hear_tone(&mut resumed).await;
            check_output(&temporary);
            control.disconnect(control.snapshot().devices[0].number);
            disconnected(&mut resumed).await;
            counts(&control, 1, 0).await;
            assert_eq!(control.snapshot().error, None);
            check_output(PC);
        }
        assert!(!pactl(&["list", "short", "sinks"]).contains("anyspeaker_"));
    }
}

#[tokio::test]
#[ignore = "Requires a Chromium-based browser, set ANYSPEAKER_CHROME to its executable"]
async fn browser_receives_webrtc_audio() {
    browser_playback(false).await;
    browser_playback(true).await;
}

#[path = "../../../src/browser_tests.rs"]
mod browser_tests;

async fn browser_playback(tcp_only: bool) {
    str0m::crypto::from_feature_flags().install_process_default();
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    // Reserve UDP for the second run. The same page should recover over
    // TCP, without rebinding WebRTC on an unrestricted ephemeral port.
    let _reserved =
        tcp_only.then(|| std::net::UdpSocket::bind(socket.local_addr().unwrap()).unwrap());
    let control = Control::new();
    let mut probe = browser_tests::Probe::new();
    let page = probe.page(player_page(control.browser_theme()), tcp_only);
    let link = launch(socket, control.clone(), tones, move |_| page.clone()).unwrap();
    probe.launch(&link);
    let result = timeout(Duration::from_secs(20), async {
        while !probe.received() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    let state = control.snapshot();
    assert!(
        result.is_ok(),
        "page opened {}, paired {}, streaming {}, mode {:?}, error {:?}",
        state.page_opened,
        state.paired,
        state.streaming,
        state.playing,
        state.error
    );
    assert_eq!(state.paired, if tcp_only { 1 } else { 2 });
    drop(probe);
    counts(&control, 0, 0).await;
}

#[tokio::test]
async fn connection_help_only_counts_the_private_page() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (control, link) = create(tones).await;
    let address = crate::connection::address(&link).unwrap();
    for (path, visited) in [
        ("/wrong", false),
        (player::ICON_PATH, false),
        (&link[format!("http://{address}").len()..], true),
    ] {
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
        client.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = vec![];
        client.read_to_end(&mut bytes).await.unwrap();
        assert_eq!(control.snapshot().page_opened, visited);
        if visited {
            assert!(bytes.starts_with(b"HTTP/1.1 200"));
        }
    }
}
