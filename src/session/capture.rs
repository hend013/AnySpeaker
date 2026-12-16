//! The audio worker takes the route when the listener is ready to receive.
use crate::{media, media::engine::CHECK_INTERVAL, network, protocol, route, rtc, Result};
use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

use tokio::sync::{mpsc, watch};

pub(super) enum Frame {
    Audio(Arc<media::engine::Output>, u32, u32),
    Offer(String),
    Bitrate(u32),
    CaptureStarted,
}

pub(super) struct Capture {
    pub(super) engine: Arc<media::engine::Engine>,
    pub(super) levels: watch::Sender<[u8; 40]>,
    pub(super) low_power: Arc<std::sync::atomic::AtomicBool>,
    pub(super) stages: Arc<network::Stages>,
    pub(super) local: std::net::SocketAddrV4,
    pub(super) remote: Option<std::net::IpAddr>,
    pub(super) native: bool,
    pub(super) video: bool,
    pub(super) eq: bool,
    pub(super) volume: crate::mixer::Level,
    pub(super) priority: bool,
    pub(super) rtp: Option<Arc<network::RtpMonitor>>,
}

pub(super) fn stream(
    mode: &str,
    capture: Capture,
    mut rx: mpsc::Receiver<String>,
    mut handoff: watch::Receiver<Option<Instant>>,
    tx: &mpsc::Sender<Frame>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(async {
            let peer = if let Some(monitor) = &capture.rtp {
                let Some(peer) = negotiate(&capture, monitor, &mut rx, tx).await? else {
                    return Ok(());
                };
                Some(peer)
            } else {
                None
            };
            let route = route::Route::new(warnings)?;
            let result = dispatch(mode, &capture, &mut rx, tx, &route, peer).await;
            // Stop the encoder and the old transport immediately. Only the
            // existing output route survives until the next capture starts.
            let deadline = *handoff.borrow();
            if let Some(until) = deadline {
                let _ =
                    tokio::time::timeout_at(until.into(), handoff.wait_for(Option::is_none)).await;
            }
            result
        })
}

// An SDP answer alone doesn't mean the browser can receive UDP. Wait for
// ICE and DTLS too, while allowing Stop to cancel a stalled handshake.
async fn negotiate(
    capture: &Capture,
    monitor: &network::RtpMonitor,
    commands: &mut mpsc::Receiver<String>,
    tx: &mpsc::Sender<Frame>,
) -> Result<Option<rtc::Peer>> {
    let remote = capture.remote.ok_or("Missing WebRTC peer address")?;
    let (mut peer, offer) = rtc::Peer::new(capture.local.into(), remote, capture.priority).await?;
    monitor
        .high_priority
        .store(peer.prioritised(), Ordering::Relaxed);
    tx.send(Frame::Offer(offer))
        .await
        .map_err(|_| "Disconnected")?;
    let timeout = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(timeout);
    while !peer.is_connected() {
        tokio::select! {
            result = peer.drive_once() => {
                if !result? {
                    return Ok(None);
                }
            },
            command = commands.recv() => match command {
                None => return Ok(None),
                Some(sdp) if sdp.starts_with("v=0") => peer.answer(&sdp)?,
                _ => {}
            },
            _ = &mut timeout => return Err("WebRTC timed out. Select Adaptive.".into()),
        }
    }
    Ok((!commands.is_closed()).then_some(peer))
}

async fn dispatch(
    mode: &str,
    capture: &Capture,
    commands: &mut mpsc::Receiver<String>,
    tx: &mpsc::Sender<Frame>,
    route: &route::Route<'_>,
    mut peer: Option<rtc::Peer>,
) -> Result<()> {
    let mut format = media::engine::Format {
        native: capture.native,
        eq: capture.eq,
        // Video changes the IMA block size. For other codecs the
        // buffering preset affects only the listener's queue and header.
        video: capture.video && mode == "ima",
        mode: mode.to_owned(),
    };
    let mut feed = capture.engine.subscribe(
        &route.capture(capture.native),
        &format,
        capture.volume.get(),
    )?;
    tx.send(Frame::CaptureStarted)
        .await
        .map_err(|_| "Disconnected")?;
    let mut last_packet = Instant::now();
    let mut last_sync: Option<Instant> = None;
    // Check the bus after dispatching audio, while the worker is already awake.
    // Two missed checks wake it independently so a stalled source still reports
    // pipeline errors and the five-second no-audio timeout.
    let mut next_check = last_packet;
    let watchdog = tokio::time::sleep(CHECK_INTERVAL * 2);
    tokio::pin!(watchdog);
    loop {
        feed.update(&capture.engine, &format, capture.volume.get())?;
        tokio::select! {
            result = async { peer.as_mut().unwrap().drive_once().await }, if peer.is_some() => {
                if !result? { return Ok(()); }
            }
            command = commands.recv() => match command {
                None => return Ok(()),
                Some(msg) if msg == "resync" && peer.is_some()
                    && last_sync.is_none_or(|at| at.elapsed() >= Duration::from_secs(45)) => {
                    drop(peer.take());
                    last_sync = Some(Instant::now());
                    let monitor = capture.rtp.as_ref().unwrap();
                    monitor.resync();
                    let Some(next) = negotiate(capture, monitor, commands, tx).await? else {
                        return Ok(());
                    };
                    peer = Some(next);
                    feed.live_edge();
                    last_packet = Instant::now();
                    if mode == "rtc256" {
                        let rate = protocol::opus_bitrate(&format.mode).unwrap();
                        tx.send(Frame::Bitrate(rate)).await.map_err(|_| "Disconnected")?;
                    }
                }
                Some(msg) => {
                    if let Some(rate) = protocol::bitrate(mode, &msg) {
                        format.mode = if rate == 128000 { "rtc" } else { "rtc256" }.into();
                        feed.update(&capture.engine, &format, capture.volume.get())?;
                        tx.send(Frame::Bitrate(rate)).await.map_err(|_| "Disconnected")?;
                    }
                }
            },
            frame = feed.next() => {
                let (packet, skipped, missing) = frame?;
                last_packet = packet.ready;
                capture.stages.observe(packet.source_interval, packet.encoding, skipped, protocol::opus_bitrate(&format.mode));
                if let (Some(peer), Some(monitor)) = (&mut peer, &capture.rtp) {
                    let delay = packet.ready.elapsed();
                    let stale = delay + packet.encoding > rtc::MAX_QUEUE;
                    capture.stages.dispatch(delay, stale);
                    if !stale {
                        peer.write(packet.opus(), packet.ready, monitor)?;
                    }
                } else if tx.send(Frame::Audio(packet, skipped, missing)).await.is_err() {
                    return Ok(());
                }
            },
            _ = &mut watchdog => {}
        }
        let now = Instant::now();
        if now < next_check {
            continue;
        }
        next_check = now + CHECK_INTERVAL;
        watchdog
            .as_mut()
            .reset((next_check + CHECK_INTERVAL).into());
        if let Some(levels) = feed.spectrum(capture.low_power.load(Ordering::Relaxed))? {
            // The UI samples the latest values on its own clock. Graphics never
            // occupy an audio queue slot or wake GTK for a separate callback.
            let _ = capture.levels.send(levels);
        }
        if now.duration_since(last_packet) > Duration::from_secs(5) {
            return Err("No audio packets. Try the alternate capture setting.".into());
        }
    }
}
