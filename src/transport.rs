//! Shared, consent-scoped transport measurements. No payloads or addresses.
use crate::network::{sample, Socket};
use serde::Serialize;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

// Measurements are scoped to this listener and this consent interval.
// Skip even a try_lock on the audio path when diagnostics are off. The
// relaxed flags are hints only. The option under the lock determines consent.
#[derive(Default)]
pub struct Stages {
    enabled: AtomicBool,
    window: Mutex<Option<StageReport>>,
}

#[derive(Default, Serialize)]
pub struct StageReport {
    capture_interval_max_us: u64,
    encode_max_us: u64,
    dispatch_max_us: u64,
    skipped_packets: u64,
    bitrate_bps: Option<u32>,
}

impl Stages {
    pub fn sharing(&self, enabled: bool) {
        let mut window = self.window.lock().unwrap();
        *window = enabled.then(StageReport::default);
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn update(&self, record: impl FnOnce(&mut StageReport)) {
        if !self.enabled.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut guard) = self.window.try_lock() {
            if let Some(s) = guard.as_mut() {
                record(s);
            }
        }
    }

    pub fn observe(
        &self,
        capture_interval: Duration,
        encoding: Duration,
        skipped: u32,
        bitrate: Option<u32>,
    ) {
        self.update(|s| {
            s.capture_interval_max_us = s
                .capture_interval_max_us
                .max(capture_interval.as_micros() as u64);
            s.encode_max_us = s.encode_max_us.max(encoding.as_micros() as u64);
            s.skipped_packets += u64::from(skipped);
            s.bitrate_bps = bitrate;
        });
    }

    pub fn dispatch(&self, delay: Duration, skipped: bool) {
        self.update(|s| {
            s.dispatch_max_us = s.dispatch_max_us.max(delay.as_micros() as u64);
            s.skipped_packets += u64::from(skipped);
        });
    }

    pub fn take(&self) -> StageReport {
        self.window
            .lock()
            .unwrap()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

// Observe the pace of encoded audio entering WebRTC, before ICE or the
// network can affect it. No RTP headers, payloads or addresses are read.
#[derive(Default, Debug, Serialize)]
pub struct RtpReport {
    pub high_priority: bool,
    pub packets: u32,
    resyncs: u32,
    interval_ms: u32,
    max_interval_us: u32,
    intervals_over_15ms: u32,
    intervals_under_5ms: u32,
}

struct RtpWindow {
    start: Instant,
    previous: Option<Instant>,
    report: RtpReport,
}

impl RtpWindow {
    fn packet(&mut self, now: Instant) {
        let r = &mut self.report;
        r.packets = r.packets.saturating_add(1);
        if let Some(last) = self.previous.replace(now) {
            let us = now.duration_since(last).as_micros().min(u32::MAX as u128) as u32;
            r.max_interval_us = r.max_interval_us.max(us);
            r.intervals_over_15ms += u32::from(us > 15_000);
            r.intervals_under_5ms += u32::from(us < 5_000);
        }
    }
}

#[derive(Default)]
pub struct RtpMonitor {
    enabled: AtomicBool,
    window: Mutex<Option<RtpWindow>>,
    pub high_priority: AtomicBool,
}

impl RtpMonitor {
    pub fn sharing(&self, enabled: bool) {
        if let Ok(mut window) = self.window.lock() {
            *window = enabled.then(|| RtpWindow {
                start: Instant::now(),
                previous: None,
                report: RtpReport::default(),
            });
            self.enabled.store(enabled, Ordering::Relaxed);
        }
    }

    pub fn resync(&self) {
        if let Ok(mut window) = self.window.lock() {
            if let Some(w) = window.as_mut() {
                // Negotiation is intentional downtime, not a capture stall.
                w.previous = None;
                w.report.resyncs += 1;
            }
        }
    }

    pub fn packet(&self) {
        // Never wait for a diagnostic read on the streaming thread.
        if !self.enabled.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut window) = self.window.try_lock() {
            if let Some(w) = window.as_mut() {
                w.packet(Instant::now());
            }
        }
    }

    pub fn take_report(&self) -> Option<RtpReport> {
        // Retain the previous timestamp across reports so a stall spanning
        // a boundary is measured. Opt-out clears the entire window.
        let mut window = self.window.lock().ok()?;
        let w = window.as_mut()?;
        let mut report = std::mem::take(&mut w.report);
        let now = Instant::now();
        report.interval_ms = now
            .duration_since(w.start)
            .as_millis()
            .min(u32::MAX as u128) as u32;
        w.start = now;
        report.high_priority = self.high_priority.load(Ordering::Relaxed);
        Some(report)
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Snapshot {
    pub rtt_ms: u32,
    pub send_queue_bytes: u32,
    pub unsent_bytes: u32,
    pub unacked_segments: u32,
    pub retransmissions: u32,
}

#[derive(Default, Clone, Copy, Debug, Serialize)]
pub struct Report {
    pub wifi_priority: bool,
    pub samples: u32,
    pub rtt_max_ms: u32,
    pub send_queue_max_bytes: u32,
    pub unsent_max_bytes: u32,
    pub unacked_max_segments: u32,
    pub retransmissions: u32,
    pub visualiser_skips: u32,
    pub ack_requests: u32,
}

pub fn linux_sample(socket: &impl std::os::fd::AsRawFd) -> Option<Snapshot> {
    let fd = socket.as_raw_fd();
    if fd < 0 {
        return None;
    }
    // SAFETY: tcp_info is an integer-only kernel ABI struct. The socket is
    // retained for this call, and each syscall writes to a correctly sized
    // local value. Reject kernels that don't provide the fields we read.
    let mut info: libc::tcp_info = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of_val(&info) as libc::socklen_t;
    let mut bytes: libc::c_int = 0;
    unsafe {
        if libc::getsockopt(
            fd,
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            (&raw mut info).cast(),
            &mut size,
        ) != 0
            || (size as usize) < std::mem::offset_of!(libc::tcp_info, tcpi_notsent_bytes) + 4
            || libc::ioctl(fd, libc::TIOCOUTQ, &mut bytes) != 0
        {
            return None;
        }
    }
    Some(Snapshot {
        rtt_ms: info.tcpi_rtt.saturating_add(500) / 1000,
        send_queue_bytes: bytes.max(0) as u32,
        unsent_bytes: info.tcpi_notsent_bytes,
        unacked_segments: info.tcpi_unacked,
        retransmissions: info.tcpi_total_retrans,
    })
}

#[derive(Default)]
pub struct Monitor {
    socket: Option<Socket>,
    pub priority: bool,
    pub latest: Option<Snapshot>,
    interval: Option<Report>,
    previous_retransmissions: Option<u32>,
}

impl Monitor {
    pub fn from_socket(socket: Option<Socket>, priority: bool) -> Self {
        Self {
            socket,
            priority,
            ..Default::default()
        }
    }
    pub fn tick(&mut self) {
        self.latest = self.socket.as_ref().and_then(sample);
        if let Some(s) = self.latest {
            self.observe(s);
        }
    }
    fn observe(&mut self, s: Snapshot) {
        let Some(r) = &mut self.interval else { return };
        r.samples = r.samples.saturating_add(1);
        r.rtt_max_ms = r.rtt_max_ms.max(s.rtt_ms);
        r.send_queue_max_bytes = r.send_queue_max_bytes.max(s.send_queue_bytes);
        r.unsent_max_bytes = r.unsent_max_bytes.max(s.unsent_bytes);
        r.unacked_max_segments = r.unacked_max_segments.max(s.unacked_segments);
        if let Some(last) = self.previous_retransmissions.replace(s.retransmissions) {
            r.retransmissions = r
                .retransmissions
                .saturating_add(s.retransmissions.wrapping_sub(last));
        }
    }
    pub fn sharing(&mut self, enabled: bool) {
        self.interval = enabled.then(|| Report {
            wifi_priority: self.priority,
            ..Default::default()
        });
        self.previous_retransmissions = None;
        if enabled {
            self.tick();
        }
    }
    pub fn take_report(&mut self) -> Option<Report> {
        let interval = self.interval.as_mut()?;
        let report = std::mem::replace(
            interval,
            Report {
                wifi_priority: self.priority,
                ..Default::default()
            },
        );
        (report.samples != 0).then_some(report)
    }
    pub fn skip_visualiser(&mut self) {
        if let Some(r) = &mut self.interval {
            r.visualiser_skips = r.visualiser_skips.saturating_add(1);
        }
    }
    pub fn request_ack(&mut self) {
        if let Some(r) = &mut self.interval {
            r.ack_requests = r.ack_requests.saturating_add(1);
        }
    }
    pub fn busy(&self) -> bool {
        self.latest
            .is_some_and(|s| s.unsent_bytes > 0 || s.rtt_ms >= 55)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stage_measurements_are_per_listener_and_consent_window() {
        let stages = Stages::default();
        stages.observe(Duration::from_secs(1), Duration::ZERO, 99, None);
        stages.sharing(true);
        stages.observe(
            Duration::from_millis(8),
            Duration::from_micros(400),
            2,
            Some(256000),
        );
        stages.observe(
            Duration::from_millis(5),
            Duration::from_micros(650),
            0,
            Some(128000),
        );
        stages.dispatch(Duration::from_millis(30), true);
        let interval = stages.take();
        assert_eq!(interval.capture_interval_max_us, 8000);
        assert_eq!(interval.encode_max_us, 650);
        assert_eq!(interval.dispatch_max_us, 30000);
        assert_eq!(interval.skipped_packets, 3);
        assert_eq!(interval.bitrate_bps, Some(128000));
        assert_eq!(stages.take().skipped_packets, 0);
        stages.dispatch(Duration::from_millis(1), true);
        stages.sharing(false);
        stages.sharing(true);
        assert_eq!(stages.take().dispatch_max_us, 0);
    }

    #[test]
    fn rtp_intervals_and_consent_boundaries() {
        let m = RtpMonitor::default();
        let start = Instant::now();
        let packet = |ms| {
            m.window
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .packet(start + std::time::Duration::from_millis(ms));
        };
        m.packet();
        assert!(m.take_report().is_none());
        m.sharing(true);
        packet(0);
        packet(10);
        let r = m.take_report().unwrap();
        assert_eq!((r.packets, r.max_interval_us), (2, 10_000));
        packet(42);
        packet(43);
        let r = m.take_report().unwrap();
        assert_eq!((r.packets, r.max_interval_us), (2, 32_000));
        assert_eq!((r.intervals_over_15ms, r.intervals_under_5ms), (1, 1));
        m.resync();
        packet(900);
        let r = m.take_report().unwrap();
        assert_eq!((r.resyncs, r.max_interval_us), (1, 0));
        m.sharing(false);
        m.packet();
        assert!(m.take_report().is_none());
        m.sharing(true);
        m.packet();
        let r = m.take_report().unwrap();
        assert_eq!((r.packets, r.max_interval_us), (1, 0));
    }
    #[test]
    fn pressure_clears_when_the_queue_drains() {
        let mut m = Monitor::default();
        assert!(!m.busy());
        for (unsent_bytes, rtt_ms, expected) in [(266, 12, true), (0, 55, true), (0, 17, false)] {
            m.latest = Some(Snapshot {
                unsent_bytes,
                rtt_ms,
                ..Default::default()
            });
            assert_eq!(m.busy(), expected);
        }
        assert!(m.take_report().is_none());
        assert!(m.interval.is_none());
    }

    #[test]
    fn fresh_reports_and_retransmission_deltas() {
        let mut m = Monitor::default();
        let obs = |n| Snapshot {
            retransmissions: n,
            rtt_ms: n,
            ..Default::default()
        };
        m.sharing(true);
        m.observe(obs(8));
        m.observe(obs(10));
        m.request_ack();
        m.skip_visualiser();
        let r = m.take_report().unwrap();
        assert_eq!(
            (
                r.rtt_max_ms,
                r.retransmissions,
                r.ack_requests,
                r.visualiser_skips
            ),
            (10, 2, 1, 1)
        );
        m.observe(obs(11));
        assert_eq!(m.take_report().unwrap().retransmissions, 1);
        m.sharing(false);
        m.observe(obs(14));
        assert!(m.take_report().is_none());
        m.sharing(true);
        m.observe(obs(20));
        assert_eq!(m.take_report().unwrap().retransmissions, 0);
    }
}
