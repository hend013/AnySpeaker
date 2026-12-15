//! The audio worker takes the route when the listener is ready to receive.
use crate::{media, network, protocol, route, rtc, Result};
use std::{
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

use tokio::sync::mpsc;

pub(super) enum Frame {
    Levels([u8; 40]),
    Audio(Arc<media::engine::Output>, u32, u32),
    Offer(String),
    Bitrate(u32),
    WebRtcStarted,
}

pub(super) struct Capture {
    pub(super) engine: Arc<media::engine::Engine>,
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
    tx: &glib::SyncSender<Frame>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())?
        .block_on(dispatch(mode, &capture, &mut rx, tx, warnings))
}

// An SDP answer alone doesn't mean the browser can receive UDP. Wait for
// ICE and DTLS too, while allowing Stop to cancel a stalled handshake.
async fn negotiate(
    capture: &Capture,
    monitor: &network::RtpMonitor,
    commands: &mut mpsc::Receiver<String>,
    tx: &glib::SyncSender<Frame>,
) -> Result<Option<rtc::Peer>> {
    let remote = capture.remote.ok_or("Missing WebRTC peer address")?;
    let (mut peer, offer) = rtc::Peer::new(capture.local.into(), remote, capture.priority).await?;
    monitor
        .high_priority
        .store(peer.prioritised(), Ordering::Relaxed);
    tx.send(Frame::Offer(offer)).map_err(|_| "Disconnected")?;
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
    tx: &glib::SyncSender<Frame>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let mut peer = if let Some(monitor) = &capture.rtp {
        let Some(p) = negotiate(capture, monitor, commands, tx).await? else {
            return Ok(());
        };
        Some(p)
    } else {
        None
    };
    let route = route::Route::new(warnings)?;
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
    if peer.is_some() {
        tx.send(Frame::WebRtcStarted).map_err(|_| "Disconnected")?;
    }
    let mut last_packet = Instant::now();
    let mut last_sync: Option<Instant> = None;
    let mut check = tokio::time::interval(Duration::from_millis(40));
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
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
                        tx.send(Frame::Bitrate(rate)).map_err(|_| "Disconnected")?;
                    }
                }
                Some(msg) => {
                    if let Some(rate) = protocol::bitrate(mode, &msg) {
                        format.mode = if rate == 128000 { "rtc" } else { "rtc256" }.into();
                        feed.update(&capture.engine, &format, capture.volume.get())?;
                        tx.send(Frame::Bitrate(rate)).map_err(|_| "Disconnected")?;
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
                } else if tx.send(Frame::Audio(packet, skipped, missing)).is_err() {
                    return Ok(());
                }
            },
            _ = check.tick() => {
                if let Some(levels) = feed.spectrum(capture.low_power.load(Ordering::Relaxed))? {
                    let _ = tx.try_send(Frame::Levels(levels));
                }
                if last_packet.elapsed() > Duration::from_secs(5) {
                    return Err("No audio packets. Try the alternate capture setting.".into());
                }
            }
        }
    }
}
