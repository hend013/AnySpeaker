use super::*;
use futures_util::{SinkExt, StreamExt};
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message as Msg},
    MaybeTlsStream, WebSocketStream,
};

type Client = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

fn tones(mut pipeline: Pipeline, stop: &AtomicBool) -> Result<()> {
    let mut i = 0;
    while !stop.load(Ordering::Acquire) {
        let chunk: Vec<f32> = (i..i + 480)
            .flat_map(|n| {
                [440., 1200.]
                    .map(move |hz| (std::f32::consts::TAU * n as f32 * hz / 48000.).sin() * 0.5)
            })
            .collect();
        pipeline.push(&chunk, 2, 48000, Instant::now())?;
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

async fn idle(control: &Control) {
    for _ in 0..200 {
        if control.snapshot().playing.is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("Audio capture did not stop");
}

async fn create(capture: fn(Pipeline, &AtomicBool) -> Result<()>) -> (Control, String) {
    let control = Control::new();
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let link = launch(socket, control.clone(), capture, player_page()).unwrap();
    (control, link)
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
    let mut first = listener(&link, "eq:video:music").await;
    let Msg::Binary(data) = next(&mut first).await else {
        panic!("Expected Opus")
    };
    assert_eq!(data.len(), 24 + 240);
    first.send(Msg::Text("ping:123".into())).await.unwrap();
    expect(&mut first, "pong:123").await;
    let mut second = listener(&link, "pcm").await;
    expect(&mut second, "Error: Another player is connected.").await;
    control.stop(false);
    expect(&mut first, "stopped").await;
    assert!(
        matches!(next(&mut first).await,Msg::Close(Some(frame)) if u16::from(frame.code)==4001)
    );
    idle(&control).await;
    let mut retry = listener(&link, "resume:music").await;
    expect(&mut retry, "stopped").await;
    let mut fresh = listener(&link, "pcm24").await;
    assert!(matches!(next(&mut fresh).await,Msg::Binary(data) if data.len()==20+6*480));
    fresh.close(None).await.unwrap();
    idle(&control).await;
}

#[tokio::test]
async fn rtc_offers_are_private_and_send_only() {
    str0m::crypto::from_feature_flags().install_process_default();
    let (control, link) = create(tones).await;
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
        ws.send(Msg::Text("resync".into())).await.unwrap();
        // Spectrum frames can already be queued when the client asks to resync.
        let new_offer = timeout(Duration::from_secs(5), async {
            loop {
                match next(&mut ws).await {
                    Msg::Text(frame) if frame.starts_with("viz:") => continue,
                    Msg::Text(offer) => break offer,
                    _ => panic!("Expected a new SDP offer"),
                }
            }
        })
        .await
        .expect("Missing new offer");
        check(&new_offer);
        ws.close(None).await.unwrap();
        idle(&control).await;
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "Only inside tests/desktop.sh with isolated PipeWire"]
async fn portable_pipewire() {
    let tmp = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{tmp}/pulse/native")
    );
    let sink = || {
        String::from_utf8(
            std::process::Command::new("pactl")
                .arg("get-default-sink")
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned()
    };
    assert_eq!(sink(), "isolated_test_output");
    let (control, link) = create(capture::run).await;
    let mut ws = listener(&link, "pcm").await;
    assert!(matches!(next(&mut ws).await, Msg::Binary(_)));
    if crate::is_flatpak() {
        assert!(player_page().contains("Audio will also play on your computer."));
        assert_eq!(sink(), "isolated_test_output");
    } else {
        assert!(sink().starts_with("anyspeaker_"));
    }
    control.stop(false);
    expect(&mut ws, "stopped").await;
    idle(&control).await;
    assert_eq!(sink(), "isolated_test_output");
    assert_eq!(control.snapshot().error, None);
}

#[tokio::test]
#[ignore = "Requires a Chromium-based browser, set ANYSPEAKER_CHROME to its executable"]
async fn browser_receives_webrtc_audio() {
    browser_playback(false).await;
    browser_playback(true).await;
}

async fn browser_playback(tcp_only: bool) {
    str0m::crypto::from_feature_flags().install_process_default();
    let status = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let socket = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    // Reserve UDP for the second run. The same page should recover over
    // TCP, without rebinding WebRTC on an unrestricted ephemeral port.
    let _reserved =
        tcp_only.then(|| std::net::UdpSocket::bind(socket.local_addr().unwrap()).unwrap());
    let control = Control::new();
    let probe = r#"
<script>
document.getElementById('toggle').click();
const rtcProbe=setInterval(async()=>{
    if(TCP_ONLY){
        if(!pc && player?.lastSeq>=20 && lastSound>0 && transport.value==='adaptive'){
            clearInterval(rtcProbe);
            fetch('http://REPORTER/received',{mode:'no-cors'});
        }
        return;
    }
    if(!pc)return;
    const stats=await pc.getStats();
    for(const report of stats.values()){
        if(report.type==='inbound-rtp' && report.kind==='audio' && report.packetsReceived>=20 && report.totalAudioEnergy>0){
            clearInterval(rtcProbe);
            fetch('http://REPORTER/received',{mode:'no-cors'});
        }
    }
},200);
</script>"#;
    let page = player_page()
        + &probe
            .replace("REPORTER", &status.local_addr().unwrap().to_string())
            .replace("TCP_ONLY", if tcp_only { "true" } else { "false" });
    let link = launch(socket, control.clone(), tones, page).unwrap();
    let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let mut browser = std::process::Command::new(
        std::env::var("ANYSPEAKER_CHROME").expect("Set ANYSPEAKER_CHROME"),
    )
    .args([
        "--headless",
        "--disable-gpu",
        "--no-first-run",
        "--disable-background-networking",
        "--autoplay-policy=no-user-gesture-required",
    ])
    .arg(format!("--user-data-dir={}", temp.display()))
    .arg(link)
    .spawn()
    .unwrap();
    let done = Arc::new(tokio::sync::Notify::new());
    let signal = done.clone();
    let reporter = Router::new().route(
        "/received",
        get(move || async move {
            signal.notify_one();
            StatusCode::NO_CONTENT
        }),
    );
    let task = tokio::spawn(async move {
        let _ = axum::serve(status, reporter).await;
    });
    let result = timeout(Duration::from_secs(16), done.notified()).await;
    task.abort();
    let state = control.snapshot();
    let _ = browser.kill();
    let _ = browser.wait();
    let _ = std::fs::remove_dir_all(temp);
    assert!(
        result.is_ok(),
        "mode {:?}, error {:?}",
        state.playing,
        state.error
    );
}
