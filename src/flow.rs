//! Bound audio in flight, including the TCP and browser queues.
// The largest adaptive target is 2 s. Allow a further 250 ms for ACKs.
use std::{collections::VecDeque, time::Instant};

const MAX_FRAMES: u32 = 48 * 2250;
const RESUME_FRAMES: u32 = 48 * 150;

#[derive(Default)]
pub struct Flow {
    video: bool,
    next: u32,
    pending: VecDeque<(u32, u32)>,
    frames: u32,
    skipped: u32,
    request_ack: bool,
}

impl Flow {
    pub fn new(video: bool) -> Self {
        Self {
            video,
            ..Self::default()
        }
    }

    pub fn acknowledge(&mut self, seq: u32) {
        // Only actual pending IDs are valid, even at sequence wraparound.
        if let Some(index) = self.pending.iter().position(|&(id, _)| id == seq) {
            for (_, count) in self.pending.drain(..=index) {
                self.frames -= count;
            }
        }
    }

    pub fn congested(&self) -> bool {
        self.skipped != 0
    }

    pub fn under_pressure(&self) -> bool {
        self.congested() || self.frames >= 48 * 140
    }

    pub fn take_ack_request(&mut self) -> bool {
        std::mem::take(&mut self.request_ack)
    }

    fn resume_frames(&self) -> u32 {
        if self.video {
            48 * 96
        } else {
            RESUME_FRAMES
        }
    }

    // A capture queue can overflow before packets reach the dispatcher.
    // Advance the timeline without adding untransmitted audio to the ACK queue.
    pub fn skip_packets(&mut self, packets: u32, frames_per_packet: u32) {
        self.skip_audio(packets, packets.saturating_mul(frames_per_packet));
    }

    pub fn skip_audio(&mut self, packets: u32, frames: u32) {
        if packets == 0 {
            return;
        }
        if !self.congested() && self.frames > self.resume_frames() {
            self.request_ack = true;
        }
        self.next = self.next.wrapping_add(packets);
        self.skipped = self.skipped.saturating_add(frames);
    }

    // Both servers use the same little-endian header. Video sync adds the
    // capture age in milliseconds, or a sentinel if the backend cannot measure it.
    pub fn write_packet(
        &mut self,
        out: &mut Vec<u8>,
        epoch: Instant,
        captured: Instant,
        frames: u32,
        age_ms: Option<u32>,
        payload: &[u8],
    ) -> bool {
        let pc_ms = captured.saturating_duration_since(epoch).as_millis() as u32;
        let dispatch_ms = captured.elapsed().as_millis().min(u32::MAX as u128) as u32;
        out.clear();
        let Some(header) = self.header(pc_ms, dispatch_ms, frames) else {
            return false;
        };
        out.reserve(24 + payload.len());
        for word in header {
            out.extend_from_slice(&word.to_le_bytes());
        }
        if self.video {
            out.extend_from_slice(&age_ms.unwrap_or(u32::MAX).to_le_bytes());
        }
        out.extend_from_slice(payload);
        true
    }

    fn header(&mut self, pc_ms: u32, dispatch_ms: u32, count: u32) -> Option<[u32; 5]> {
        // Video sync ACKs roughly every 40 ms. Limit the amount of stale
        // audio that TCP can deliver after an interruption.
        let (max_dispatch, max_frames) = if self.video {
            // One Video sync reserve can still be in transit when we
            // resume. Keep the hard cap to prevent replaying a long queue.
            (80, 48 * 260)
        } else {
            (2250, MAX_FRAMES)
        };
        if dispatch_ms > max_dispatch
            || self.frames + count > max_frames
            || (self.congested() && self.frames > self.resume_frames())
        {
            self.skip_packets(1, count);
            return None;
        }
        let seq = self.next;
        self.next = seq.wrapping_add(1);
        self.frames += count;
        self.pending.push_back((seq, count));
        Some([
            pc_ms,
            dispatch_ms,
            seq,
            self.frames / 48,
            std::mem::take(&mut self.skipped),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_wire_format() {
        let mut packet = vec![0; 1024];
        for (video, age, expected) in [
            (false, Some(7), None),
            (true, Some(7), Some(7u32)),
            (true, None, Some(u32::MAX)),
        ] {
            let mut flow = Flow::new(video);
            let now = Instant::now();
            assert!(flow.write_packet(&mut packet, now, now, 480, age, &[1, 2]));
            // Dispatch time depends on the OS. Check the other four header fields.
            assert_eq!(&packet[..4], &[0; 4]);
            assert_eq!(&packet[8..20], &[0, 0, 0, 0, 10, 0, 0, 0, 0, 0, 0, 0]);
            let offset = if let Some(value) = expected {
                assert_eq!(&packet[20..24], &value.to_le_bytes());
                24
            } else {
                20
            };
            assert_eq!(&packet[offset..], &[1, 2]);
            assert!(!flow.write_packet(&mut packet, now, now, MAX_FRAMES + 1, age, &[3]));
            assert!(packet.is_empty());
        }
    }

    #[test]
    fn slow_receiver_returns_to_live_edge() {
        let mut flow = Flow::default();
        for id in 0..225 {
            assert_eq!(flow.header(0, 0, 480).unwrap()[2], id);
        }
        for _ in 0..300 {
            assert_eq!(flow.header(0, 0, 480), None);
        }
        flow.acknowledge(500);
        assert_eq!(flow.frames, MAX_FRAMES);
        flow.acknowledge(199);
        assert!(flow.header(0, 0, 480).is_none());
        flow.acknowledge(224);
        assert_eq!(flow.header(5, 1, 480), Some([5, 1, 526, 10, 301 * 480]));
        assert!(!flow.congested());
    }

    #[test]
    fn video_limits_backlog_and_discards_stale_dispatches() {
        let mut flow = Flow::new(true);
        for _ in 0..24 {
            assert!(flow.header(0, 0, 505).is_some());
        }
        assert!(flow.header(0, 0, 505).is_none());
        assert!(flow.take_ack_request());
        flow.acknowledge(13);
        assert!(flow.header(0, 0, 505).is_none());
        assert!(!flow.take_ack_request());
        flow.acknowledge(23);
        assert!(flow.header(0, 81, 505).is_none());
        assert_eq!(flow.header(1, 0, 505), Some([1, 0, 27, 10, 3 * 505]));
    }

    #[test]
    fn partial_ack_recovers_without_replaying_a_stale_queue() {
        let mut flow = Flow::new(true);
        for seq in 0..26 {
            assert!(flow.header(seq * 10, 0, 480).is_some());
            assert_eq!(flow.under_pressure(), seq >= 13);
        }
        assert!(flow.header(260, 0, 480).is_none());
        assert!(flow.take_ack_request());
        flow.acknowledge(999); // Unknown receipts cannot reopen the window.
        assert!(flow.header(270, 0, 480).is_none());
        assert!(!flow.take_ack_request());
        flow.acknowledge(16); // 90 ms still pending, down from 260.
        assert_eq!(flow.header(280, 0, 480), Some([280, 0, 28, 100, 960]));
        assert!(!flow.under_pressure());
    }

    #[test]
    fn capture_queue_overflow_preserves_ack_window_and_reports_the_gap_once() {
        let mut flow = Flow::new(true);
        for seq in 0..12 {
            assert_eq!(flow.header(0, 0, 480).unwrap()[2], seq);
        }
        flow.skip_packets(0, 480);
        assert!(!flow.take_ack_request());
        flow.skip_packets(2, 480);
        assert!(flow.header(0, 0, 480).is_none());
        assert!(flow.take_ack_request());
        flow.acknowledge(13); // A dropped block cannot acknowledge audio.
        assert_eq!(flow.frames, 12 * 480);
        flow.skip_packets(4, 480);
        assert!(!flow.take_ack_request());
        flow.acknowledge(2); // 90 ms pending, below the Video sync threshold.
        assert_eq!(flow.header(0, 0, 480), Some([0, 0, 19, 100, 7 * 480]));
        assert_eq!(flow.header(0, 0, 480), Some([0, 0, 20, 110, 0]));
        flow.acknowledge(20);
        flow.skip_packets(2, 505);
        assert!(!flow.take_ack_request());
        assert_eq!(flow.header(0, 0, 505), Some([0, 0, 23, 10, 1010]));
    }

    #[test]
    fn stale_dispatch_and_sequence_wrap() {
        let mut flow = Flow {
            next: u32::MAX,
            ..Default::default()
        };
        flow.header(0, 0, 1017);
        assert_eq!(flow.header(1, 2300, 1017), None);
        assert_eq!(flow.header(2, 0, 1017), Some([2, 0, 1, 42, 1017]));
        flow.acknowledge(1);
        flow.acknowledge(u32::MAX);
        assert!(flow.pending.is_empty());
        assert_eq!(flow.frames, 0);
    }
}
