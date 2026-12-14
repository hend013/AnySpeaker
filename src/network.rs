// Linux socket statistics are sampled on the GTK thread. No packet capture,
// external commands, endpoints or audio data are needed.
use gio::prelude::*;
use serde::Serialize;
use soup::WebsocketConnection as Socket;
use std::{
    os::fd::AsRawFd,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Instant,
};

// Observe the pace of encoded audio entering webrtcbin, before ICE or the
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

fn sample(socket: &gio::Socket) -> Option<Snapshot> {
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

fn connection(ws: &Socket) -> Option<gio::Socket> {
    let mut stream = ws.io_stream()?;
    // Some versions of libsoup wrap the GSocketConnection in a SoupIOStream.
    // Fail open for other implementations without the base-iostream property.
    if !stream.is::<gio::SocketConnection>() {
        stream.find_property("base-iostream")?;
        stream = stream
            .property_value("base-iostream")
            .get::<Option<gio::IOStream>>()
            .ok()??;
    }
    Some(stream.downcast::<gio::SocketConnection>().ok()?.socket())
}

#[derive(Default)]
pub struct Monitor {
    socket: Option<gio::Socket>,
    pub priority: bool,
    pub latest: Option<Snapshot>,
    interval: Option<Report>,
    previous_retransmissions: Option<u32>,
}

impl Monitor {
    pub fn new(ws: &Socket) -> Self {
        let socket = connection(ws);
        let priority = socket
            .as_ref()
            .and_then(|s| s.option(libc::IPPROTO_IP, libc::IP_TOS).ok())
            .is_some_and(|v| v >> 2 == 32);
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
        assert!(m.take_report().is_none());
        m.sharing(true);
        packet(100);
        assert_eq!(m.take_report().unwrap().max_interval_us, 0);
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
