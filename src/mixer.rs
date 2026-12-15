//! Streaming pages can adjust the PC master. Personal levels stay independent.
//! The monitor already includes system gain. Only personal gain enters the encoder.
use crate::{protocol, route::Master};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};

const UNSET: u8 = u8::MAX;

#[derive(Clone, Debug)]
pub struct Level(Arc<AtomicU8>);

impl Default for Level {
    fn default() -> Self {
        Self(Arc::new(AtomicU8::new(UNSET)))
    }
}

impl Level {
    pub fn get(&self) -> u8 {
        self.0.load(Ordering::Relaxed).min(100)
    }

    pub fn set(&self, percent: u8) {
        self.0.store(percent.min(100), Ordering::Relaxed);
    }
}

pub struct Channel {
    pub number: u64,
    // A rejoin gets a fresh control ID but keeps its original default name.
    default_number: u64,
    pub name: String,
    pub personal: Level,
    pub reconnect: Option<String>,
    master: Master,
    ack: Option<u32>,
    sent: Option<(u32, u8, u8)>,
}

impl Channel {
    pub fn new(number: u64, master: &Master) -> Self {
        Self {
            number,
            default_number: number,
            name: String::new(),
            personal: Level::default(),
            reconnect: None,
            master: master.clone(),
            ack: None,
            sent: None,
        }
    }

    pub fn label(&self) -> String {
        if self.name.is_empty() {
            format!("Device {}", self.default_number)
        } else {
            self.name.clone()
        }
    }

    pub fn start(&mut self, percent: u8) -> Level {
        // Support the older gain prefix without clobbering the desktop's
        // pre-Play adjustment or resetting a paired page on a stream restart.
        if self.ack.is_none() {
            let _ = self.personal.0.compare_exchange(
                UNSET,
                percent.min(100),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
        self.personal.clone()
    }

    // Both sliders use one request sequence per pairing. Only the session
    // knows whether this particular page is currently streaming.
    pub fn receive(&mut self, message: &str, streaming: bool) -> Option<String> {
        if message == "reconnect" {
            let ticket = self.reconnect.get_or_insert_with(protocol::pair_token);
            return Some(format!("reconnect:{ticket}"));
        }
        if let Some(raw) = message.strip_prefix("name:") {
            self.name = clean_name(raw);
            return Some(format!("named:{}", self.label()));
        }
        if message == "mixer" {
            self.ack.get_or_insert(0);
            self.sent = None;
        } else {
            let (control, request) = message.split_once(':')?;
            let (id, value) = request.split_once(':')?;
            if id.len() > 10 || !id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let id = id.parse::<u32>().ok()?;
            if id <= self.ack? {
                return None;
            }
            let percent = protocol::percent(value)?;
            match control {
                "level" => self.personal.set(percent),
                "master" if streaming => self.master.set_streaming(percent),
                // A final drag event can race Stop. Acknowledge its ID with
                // the unchanged PC value so the next Play stays in sync.
                "master" => {}
                _ => return None,
            }
            self.ack = Some(id);
        }
        self.sync()
    }

    pub fn sync(&mut self) -> Option<String> {
        let ack = self.ack?;
        let level = self.personal.get();
        let master = self.master.get();
        let snapshot = (ack, level, master);
        if self.sent.replace(snapshot) == Some(snapshot) {
            return None;
        }
        Some(format!("mix:{ack}:{level}:{master}"))
    }
}

// A ticket is scoped to a launch and is never a playback token. Only
// accidental disconnects save state. No socket, stream or route survives.
#[derive(Default)]
pub struct Recovery(std::collections::VecDeque<Saved>);

struct Saved {
    ticket: String,
    expires: std::time::Instant,
    default_number: u64,
    name: String,
    level: u8,
}

impl Recovery {
    pub fn purge(&mut self) {
        let now = std::time::Instant::now();
        while self.0.front().is_some_and(|s| s.expires <= now) {
            self.0.pop_front();
        }
    }

    pub fn remember(&mut self, channel: &Channel) {
        let Some(ticket) = &channel.reconnect else {
            return;
        };
        self.purge();
        if self.0.len() >= protocol::MAX_DEVICES {
            self.0.pop_front();
        }
        self.0.push_back(Saved {
            ticket: ticket.clone(),
            expires: std::time::Instant::now() + std::time::Duration::from_secs(30),
            default_number: channel.default_number,
            name: channel.name.clone(),
            level: channel.personal.get(),
        });
    }

    pub fn redeem(&mut self, ticket: &str, channel: &mut Channel) -> bool {
        self.purge();
        let Some(i) = self.0.iter().position(|s| s.ticket == ticket) else {
            return false;
        };
        let saved = self.0.remove(i).unwrap();
        channel.default_number = saved.default_number;
        channel.name = saved.name;
        channel.personal.set(saved.level);
        true
    }
}

// Keep names single-line, bounded and free of directional overrides. Views
// render these as plain text. Do not include names in diagnostics or URLs.
pub(crate) fn clean_name(raw: &str) -> String {
    let mut text = String::new();
    for c in raw.chars().take(128) {
        if c.is_whitespace() {
            if !text.is_empty() && !text.ends_with(' ') {
                text.push(' ');
            }
        } else if !c.is_control()
            && !matches!(c,
            '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' |
            '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            text.push(c);
        }
    }
    text.chars()
        .take(32)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_is_single_use_and_does_not_restore_acknowledgements() {
        let master = Master::default();
        let mut old = Channel::new(1, &master);
        old.receive("name:Desk", false);
        old.receive("mixer", false);
        old.receive("level:8:25", true);
        let response = old.receive("reconnect", true).unwrap();
        let ticket = response.strip_prefix("reconnect:").unwrap();
        let mut new = Channel::new(2, &master);
        let mut saved = Recovery::default();
        saved.remember(&old);
        assert!(!saved.redeem("unknown", &mut new));
        assert!(saved.redeem(ticket, &mut new));
        assert_eq!(new.number, 2);
        assert_eq!(new.label(), "Desk");
        assert_eq!(new.receive("name:", false).unwrap(), "named:Device 1");
        assert_eq!(new.receive("mixer", false).unwrap(), "mix:0:25:100");
        assert!(new.reconnect.is_none());
        assert!(!saved.redeem(ticket, &mut new));
        saved.remember(&old);
        saved.0[0].expires = std::time::Instant::now();
        assert!(!saved.redeem(ticket, &mut new));
    }

    #[test]
    fn paired_levels_are_independent_and_follow_the_pc_master() {
        let master = Master::default();
        let mut a = Channel::new(1, &master);
        let mut b = Channel::new(2, &master);
        assert_eq!(a.start(100).get(), 100);
        for ch in [&mut a, &mut b] {
            assert_eq!(ch.receive("master:1:22", true), None);
            assert_eq!(ch.receive("mixer", false).as_deref(), Some("mix:0:100:100"));
            for bad in [
                "level:0:0",
                "level:1:101",
                "level:1:-1",
                "level:+1:0",
                "master:0",
                "master:0:75",
                "master:1:101",
                "master:1:-1",
                "master:4294967296:0",
                "master:1:0:1",
                "level:1:2:0",
            ] {
                assert_eq!(ch.receive(bad, true), None);
            }
        }
        assert_eq!(
            a.receive("level:1:55", false).as_deref(),
            Some("mix:1:55:100")
        );
        assert_eq!(a.receive("level:1:0", true), None);
        assert_eq!(b.sync(), None);
        master.set(33);
        assert_eq!(a.sync().as_deref(), Some("mix:1:55:33"));
        assert_eq!(b.sync().as_deref(), Some("mix:0:100:33"));
        assert_eq!(a.start(100).get(), 55);
        assert_eq!(b.start(35).get(), 100);
        master.set(0);
        assert_eq!(a.sync().as_deref(), Some("mix:1:55:0"));
        assert_eq!(a.personal.get(), 55);
        master.set(100);
        assert_eq!(a.personal.get(), 55);
        a.personal.set(23);
        assert_eq!(a.sync().as_deref(), Some("mix:1:23:100"));
        assert_eq!(a.sync(), None);
        assert_eq!(b.personal.get(), 100);
    }

    #[test]
    fn only_a_streaming_page_can_change_the_shared_master() {
        let master = Master::default();
        let mut a = Channel::new(1, &master);
        let mut b = Channel::new(2, &master);
        a.receive("mixer", false);
        b.receive("mixer", false);
        a.receive("level:1:40", true);
        assert_eq!(a.receive("master:1:11", true), None);
        assert_eq!(master.get(), 100);
        assert_eq!(a.receive("master:2:0", true).unwrap(), "mix:2:40:0");
        assert_eq!(b.sync().unwrap(), "mix:0:100:0");
        assert_eq!(b.receive("master:1:60", false).unwrap(), "mix:1:100:0");
        assert_eq!(b.receive("master:1:60", true), None);
        assert_eq!(master.get(), 0);
        assert_eq!(b.receive("master:2:60", true).unwrap(), "mix:2:100:60");
        assert_eq!(a.sync().unwrap(), "mix:2:40:60");
        assert_eq!(a.receive("level:2:75", true), None);
        assert_eq!(a.personal.get(), 40);
    }

    #[test]
    fn desktop_adjustment_wins_before_first_play() {
        let mut channel = Channel::new(3, &Master::default());
        channel.personal.set(0);
        assert_eq!(channel.start(100).get(), 0);
        assert_eq!(
            channel.receive("mixer", false).as_deref(),
            Some("mix:0:0:100")
        );
    }

    #[test]
    fn names_can_be_edited_and_cleared() {
        let mut channel = Channel::new(8, &Master::default());
        assert_eq!(channel.receive("name:", false).unwrap(), "named:Device 8");
        assert!(channel.name.is_empty());
        assert_eq!(channel.label(), "Device 8");
        assert_eq!(
            channel
                .receive("name:  Sean’s\t  iPad\n\u{202e}", false)
                .as_deref(),
            Some("named:Sean’s iPad")
        );
        assert_eq!(channel.label(), "Sean’s iPad");
        channel.receive(&format!("name:{}", "音".repeat(80)), false);
        assert_eq!(channel.name.chars().count(), 32);
        assert_eq!(channel.receive("name:", false).unwrap(), "named:Device 8");
        assert_eq!(channel.label(), "Device 8");
    }
}
