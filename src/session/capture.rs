//! The audio worker holds the route until streaming or negotiation ends.
use crate::{media, network, protocol, route, Result};
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

pub(super) enum Frame {
    Started,
    Levels([u8; 40]),
    Audio(media::Packet, Instant, u32),
    Offer(String),
}

pub(super) struct Capture {
    pub(super) local: std::net::SocketAddrV4,
    pub(super) native: bool,
    pub(super) video: bool,
    pub(super) eq: bool,
    pub(super) priority: bool,
    pub(super) rtp: Option<Arc<network::RtpMonitor>>,
}

pub(super) fn stream(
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
            let count = protocol::sample_frames(mode, &packet.data)?;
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
