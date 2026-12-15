//! Release benchmark for the GTK capture and Adaptive dispatch path. The
//! loopback receivers are part of the measured process. The tone generator
//! and the isolated audio server run separately in tests/desktop.sh.
use super::{poll, stop, Socket, State, StopReason, WebsocketState};
use crate::{protocol, run, serve, ui};
use glib::translate::IntoGlib;
use serde::{Deserialize, Serialize};
use soup::prelude::{ServerExt, SessionExtManual};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    env, fs,
    net::{Ipv4Addr, SocketAddrV4},
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Debug, Serialize, Deserialize)]
struct Measurement {
    listeners: usize,
    seconds: f64,
    cpu_percent: f64,
    peak_rss_kib: u64,
    dispatch_p95_ms: u32,
    capture_age_p95_ms: u32,
    skipped_frames: u64,
    min_packets_per_second: f64,
    total_payload_kbps: f64,
}

// Keep a histogram, not a trace of every packet in a multi-hour run.
#[derive(Default)]
struct Samples {
    dispatch: BTreeMap<u32, u64>,
    age: BTreeMap<u32, u64>,
    packets: [u64; protocol::MAX_DEVICES],
    signal: [bool; protocol::MAX_DEVICES],
    bytes: u64,
    skipped: u64,
    error: Option<String>,
}

fn p95(histogram: &BTreeMap<u32, u64>) -> u32 {
    let mut remaining = (histogram.values().sum::<u64>() * 95).div_ceil(100);
    for (&ms, &count) in histogram {
        if count >= remaining {
            return ms;
        }
        remaining -= count;
    }
    panic!("Missing packet timings");
}

fn listen(ws: &Socket, index: usize, samples: Rc<RefCell<Samples>>) {
    let latest = Cell::new(None::<u32>);
    ws.connect_message(move |socket, kind, data| {
        if socket.state() != WebsocketState::Open {
            return;
        }
        if kind == soup::WebsocketDataType::Binary.into_glib() {
            let mut samples = samples.borrow_mut();
            if data.len() != 264 || protocol::sample_frames("music", &data[24..]).is_err() {
                samples.error = Some("Invalid Video sync Opus packet".into());
                return;
            }
            let word = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
            let seq = word(8);
            let skipped = word(16);
            if let Some(previous) = latest.replace(Some(seq)) {
                if seq != previous.wrapping_add(1 + skipped / 480) {
                    samples.error = Some("Unreported sequence discontinuity".into());
                }
            }
            samples.packets[index] += 1;
            samples.bytes += (data.len() - 24) as u64;
            samples.skipped += u64::from(skipped);
            *samples.dispatch.entry(word(4)).or_default() += 1;
            let age = word(20);
            if age != u32::MAX {
                *samples.age.entry(age).or_default() += 1;
            }
            // Video sync sends cumulative ACKs about every 40 ms.
            if seq % 4 == 3 {
                socket.send_text(&format!("ack:{seq}"));
            }
        } else if data.as_ref() == b"ack?" {
            if let Some(seq) = latest.get() {
                socket.send_text(&format!("ack:{seq}"));
            }
        } else if let Some(levels) = data.strip_prefix(b"viz:") {
            samples.borrow_mut().signal[index] |= levels.iter().any(|&value| value > 40);
        } else if data.starts_with(b"Error:") {
            samples.borrow_mut().error = Some(String::from_utf8_lossy(data).into_owned());
        }
    });
    ws.send_text("video:music");
}

fn cpu_seconds() -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes to the valid timespec for this call.
    let status = unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut ts) };
    assert_eq!(status, 0);
    ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
}

fn rss_kib() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let rss = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .unwrap();
    rss.split_whitespace().next().unwrap().parse().unwrap()
}

async fn measure(
    state: &State,
    sockets: &[Socket],
    samples: &RefCell<Samples>,
    duration: Duration,
) -> Measurement {
    let listeners = sockets.len();
    let warmup = Instant::now();
    let tick = || glib::timeout_future(Duration::from_millis(50));
    while samples.borrow().packets[..listeners]
        .iter()
        .any(|&n| n < 100)
    {
        tick().await;
        let _ = poll(state);
        assert!(
            warmup.elapsed() < Duration::from_secs(8),
            "Warm-up timed out"
        );
        assert_eq!(samples.borrow().error, None);
    }
    samples.replace(Samples::default());
    let mut peak_rss_kib = rss_kib();
    let mut next_sample = Duration::from_millis(250);
    let mut heartbeat = Duration::ZERO;
    let start = Instant::now();
    let cpu = cpu_seconds();
    while start.elapsed() < duration {
        tick().await;
        let _ = poll(state);
        assert_eq!(samples.borrow().error, None);
        if start.elapsed() >= heartbeat {
            for socket in sockets {
                assert_eq!(socket.state(), WebsocketState::Open);
                socket.send_text("ping:1");
            }
            heartbeat += Duration::from_secs(2);
        }
        if start.elapsed() >= next_sample {
            peak_rss_kib = peak_rss_kib.max(rss_kib());
            next_sample += Duration::from_millis(250);
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    let cpu_percent = (cpu_seconds() - cpu) / seconds * 100.;
    let samples = samples.take();
    assert!(
        samples.signal[..listeners].iter().all(|&active| active),
        "Missing test tone"
    );
    let min_packets = *samples.packets[..listeners].iter().min().unwrap();
    Measurement {
        listeners,
        seconds,
        cpu_percent,
        peak_rss_kib,
        dispatch_p95_ms: p95(&samples.dispatch),
        capture_age_p95_ms: p95(&samples.age),
        skipped_frames: samples.skipped,
        min_packets_per_second: min_packets as f64 / seconds,
        total_payload_kbps: samples.bytes as f64 * 0.008 / seconds,
    }
}

#[test]
#[ignore = "run with bash tests/desktop.sh --bench on an isolated audio server"]
fn streaming() {
    let runtime = env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        env::var("PULSE_SERVER").unwrap(),
        format!("unix:{runtime}/pulse/native")
    );
    assert_eq!(env::var("PIPEWIRE_RUNTIME_DIR").unwrap(), runtime);
    let output = || run("pactl", &["get-default-sink"]).unwrap();
    assert_eq!(output(), "isolated_test_output");
    let duration = Duration::from_secs(
        env::var("ANYSPEAKER_BENCH_SECONDS")
            .unwrap()
            .parse()
            .unwrap(),
    );
    gtk::init().unwrap();
    let state = State::default();
    let origin = "http://127.0.0.1";
    let server = serve(
        origin,
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
        "/bench/",
        state.clone(),
        ui::direct_capture_option(),
        ui::wifi_priority_option(),
    );
    server
        .listen_local(0, soup::ServerListenOptions::IPV4_ONLY)
        .unwrap();
    let url = format!("ws://127.0.0.1:{}/bench-stream", server.uris()[0].port());
    let client = soup::Session::new();
    let samples = Rc::new(RefCell::new(Samples::default()));
    let mut results = Vec::new();
    glib::MainContext::default().block_on(async {
        let mut sockets = Vec::new();
        for listeners in [1, 2, 4, 8] {
            while sockets.len() < listeners {
                let socket = client
                    .websocket_connect_async_future(
                        &soup::Message::new("GET", &url).unwrap(),
                        Some(origin),
                        &[protocol::WS_PROTOCOL],
                        glib::Priority::DEFAULT,
                    )
                    .await
                    .unwrap();
                listen(&socket, sockets.len(), samples.clone());
                sockets.push(socket);
            }
            let row = measure(&state, &sockets, &samples, duration).await;
            println!("{}", serde_json::to_string(&row).unwrap());
            results.push(row);
        }
        stop(&state, StopReason::Desktop);
        while !state.borrow().active.is_empty() {
            glib::timeout_future(Duration::from_millis(20)).await;
            let _ = poll(&state);
        }
    });
    ServerExt::disconnect(&server);
    assert_eq!(output(), "isolated_test_output");
    if let Some(path) = env::var_os("ANYSPEAKER_BENCH_REPORT") {
        serde_json::to_writer_pretty(fs::File::create_new(path).unwrap(), &results).unwrap();
    }
    let baseline: Option<Vec<Measurement>> = env::var_os("ANYSPEAKER_BENCH_BASELINE")
        .map(|path| serde_json::from_slice(&fs::read(path).unwrap()).unwrap());
    for row in &results {
        assert_eq!(row.skipped_frames, 0, "{row:?}");
        assert!(row.min_packets_per_second >= 95., "{row:?}");
        // Compare on the same host. Include fixed margins for low-CPU and
        // sub-millisecond readings, where ratios alone are unstable.
        if let Some(base) = &baseline {
            let old = base
                .iter()
                .find(|b| b.listeners == row.listeners)
                .expect("Missing baseline stage");
            assert!(
                row.cpu_percent <= old.cpu_percent * 1.25 + 1.,
                "{row:?} vs {old:?}"
            );
            assert!(
                row.peak_rss_kib as f64 <= old.peak_rss_kib as f64 * 1.15 + 2048.,
                "{row:?} vs {old:?}"
            );
            assert!(
                row.dispatch_p95_ms <= old.dispatch_p95_ms + 5,
                "{row:?} vs {old:?}"
            );
            assert!(
                row.capture_age_p95_ms <= old.capture_age_p95_ms + 5,
                "{row:?} vs {old:?}"
            );
        }
    }
}
