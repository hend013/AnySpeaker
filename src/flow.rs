// Bound audio already handed to libsoup, including TCP and browser queues.
// The largest adaptive target is 2 s. Allow a further 250 ms for ACKs.
use std::collections::VecDeque;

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

    pub fn header(&mut self, pc_ms: u32, dispatch_ms: u32, count: u32) -> Option<[u32; 5]> {
        let seq = self.next;
        self.next = seq.wrapping_add(1);
        // Video sync ACKs roughly every 40 ms. Limit the amount of stale
        // audio that TCP can deliver after an interruption.
        let (max_dispatch, max_frames, resume) = if self.video {
            // One Video sync reserve can still be in transit when we
            // resume. Keep the hard cap to prevent replaying a long queue.
            (80, 48 * 260, 48 * 96)
        } else {
            (2250, MAX_FRAMES, RESUME_FRAMES)
        };
        if dispatch_ms > max_dispatch
            || self.frames + count > max_frames
            || (self.congested() && self.frames > resume)
        {
            if !self.congested() && self.frames > resume {
                self.request_ack = true;
            }
            self.skipped = self.skipped.saturating_add(count);
            return None;
        }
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
