//! Wire format and playback settings shared by both desktop front ends.
use crate::Result;

// TCP serves the player and Adaptive audio. WebRTC binds UDP on the
// same address and port number at playback time only.
pub const PORT: u16 = 8090;
pub const TITLE: &str = "AnySpeaker";
pub const PROJECT: &str = "https://github.com/hend013/AnySpeaker";
pub const APP_ID: &str = env!("CARGO_PKG_NAME");
pub const WS_PROTOCOL: &str = "anyspeaker-v3";

// A paired browser owns one idle control socket and at most one audio
// connection. Bound the number of simultaneous encoders and flow queues.
pub const MAX_DEVICES: usize = 8;
// Covers a WebRTC negotiation and its Adaptive fallback. A lost replacement
// must never leave the last listener's audio on the temporary sink indefinitely.
pub const SWITCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
pub const DISCONNECTED: u16 = 4002;
pub const DISCONNECT_REASON: &str = "Disconnected on PC";
pub const LOST_PAIR: &str = "Error: Pairing expired.";
pub const PAIR_BUSY: &str = "Error: Device already streaming.";
pub const FULL: &str = "Error: All device slots are in use.";

pub fn pair_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

// Kept outside URLs and logs. A malformed envelope can never fall through
// to the legacy, one-socket form of a playback request.
pub fn listen(msg: &str) -> Option<(Option<&str>, &str)> {
    let Some(rest) = msg.strip_prefix("listen:") else {
        return Some((None, msg));
    };
    let (token, request) = rest.split_once(':')?;
    (token.len() == 32
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && !request.is_empty())
    .then_some((Some(token), request))
}

pub fn opus_bitrate(mode: &str) -> Option<u32> {
    match mode {
        "rtc" => Some(128_000),
        "rtc256" => Some(256_000),
        "rtc320" => Some(320_000),
        _ => None,
    }
}

pub fn adaptive(mode: &str) -> bool {
    matches!(mode, "music" | "ima" | "pcm" | "pcm24" | "flac")
}

// An optional initial gain prevents a burst at full volume on reconnect.
pub fn start(msg: &str) -> Option<(&str, bool, bool, u8, bool)> {
    let (msg, gain) = if let Some(rest) = msg.strip_prefix("gain:") {
        let (value, mode) = rest.split_once(':')?;
        (mode, percent(value)?)
    } else {
        (msg, 100)
    };
    let sync = msg.strip_prefix("sync:");
    let (mode, video, eq) = playback(sync.unwrap_or(msg))?;
    (sync.is_none() || (mode == "pcm" && !video)).then_some((mode, video, eq, gain, sync.is_some()))
}

pub fn epoch() -> std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *START.get_or_init(std::time::Instant::now)
}

pub fn clock_reply(msg: &str) -> Option<String> {
    let id = msg.strip_prefix("clock:")?.parse::<u32>().ok()?;
    Some(format!(
        "clock:{id}:{}",
        epoch().elapsed().as_millis() as u32
    ))
}

// Only Auto can change the rate, and only within the negotiated ceiling.
pub fn bitrate(mode: &str, msg: &str) -> Option<u32> {
    match (mode, msg) {
        ("rtc256", "bitrate:128000") => Some(128000),
        ("rtc256", "bitrate:256000") => Some(256000),
        _ => None,
    }
}

pub(crate) fn percent(value: &str) -> Option<u8> {
    if value.len() > 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|n| *n <= 100)
}

pub fn volume(msg: &str) -> Option<u8> {
    percent(msg.strip_prefix("volume:")?)
}

// Only recognized playback commands can start or resume a stream.
pub fn playback(msg: &str) -> Option<(&str, bool, bool)> {
    let eq = msg.starts_with("eq:");
    let msg = msg.strip_prefix("eq:").unwrap_or(msg);
    let video = msg.starts_with("video:");
    let codec = msg.strip_prefix("video:").unwrap_or(msg);
    (adaptive(codec) || (!video && opus_bitrate(codec).is_some())).then_some((codec, video, eq))
}

// Flow control is measured in stereo sample frames, never compressed bytes.
pub fn sample_frames(mode: &str, packet: &[u8]) -> Result<u32> {
    match mode {
        // Single 10 ms CELT frame, 192 kbit/s CBR. The first byte
        // encodes bandwidth, frame duration, stereo and packet framing.
        "music" if packet.len() == 240 && packet[0] & 0x9b == 0x90 => Ok(480),
        "ima" if packet.len() == 512 => Ok(505),
        "ima" if packet.len() == 1024 => Ok(1017),
        "pcm" if !packet.is_empty() && packet.len().is_multiple_of(4) => {
            Ok(packet.len() as u32 / 4)
        }
        "pcm24" if !packet.is_empty() && packet.len().is_multiple_of(6) => {
            Ok(packet.len() as u32 / 6)
        }
        // Fixed 1024-sample FLAC frame at 48 kHz. The browser decodes each
        // frame independently so a skip never needs a new stream header.
        "flac" if packet.starts_with(&[0xff, 0xf8, 0xaa]) => Ok(1024),
        _ => Err(format!("Unexpected {mode} audio packet")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_settings() {
        assert_eq!(playback("eq:video:music"), Some(("music", true, true)));
        assert_eq!(playback("eq:rtc256"), Some(("rtc256", false, true)));
        assert_eq!(playback("video:ima"), Some(("ima", true, false)));
        for bad in [
            "eq:diag:on",
            "video:rtc",
            "eq:eq:pcm",
            "resume:music",
            "video:",
        ] {
            assert!(playback(bad).is_none());
        }
    }

    #[test]
    fn pair_envelopes_keep_token_and_playback_separate() {
        let token = pair_token();
        let mode = "resume:gain:50:eq:video:music";
        assert_ne!(token, pair_token());
        assert_eq!(
            listen(&format!("listen:{token}:{mode}")),
            Some((Some(token.as_str()), mode))
        );
        assert_eq!(listen(mode), Some((None, mode)));
        assert_eq!(listen("listen::pcm"), None);
        assert_eq!(listen(&format!("listen:{token}:")), None);
        assert_eq!(listen(&format!("listen:{}:pcm", "z".repeat(32))), None);
    }

    #[test]
    fn stream_volume_is_bounded_and_cannot_start_playback() {
        assert_eq!(
            start("gain:0:eq:video:music"),
            Some(("music", true, true, 0, false))
        );
        assert_eq!(start("rtc"), Some(("rtc", false, false, 100, false)));
        assert_eq!(
            start("gain:67:sync:eq:pcm"),
            Some(("pcm", false, true, 67, true))
        );
        for bad in ["sync:video:pcm", "sync:rtc", "sync:music", "sync:sync:pcm"] {
            assert!(start(bad).is_none());
        }
        assert_eq!(bitrate("rtc256", "bitrate:128000"), Some(128000));
        assert_eq!(bitrate("rtc", "bitrate:256000"), None);
        assert_eq!(bitrate("rtc256", "bitrate:320000"), None);
        assert!(clock_reply("clock:42").unwrap().starts_with("clock:42:"));
        assert!(clock_reply("clock:-1").is_none());
        assert_eq!(volume("volume:55"), Some(55));
        assert_eq!(volume("volume:100"), Some(100));
        assert_eq!(volume("volume:0"), Some(0));
        for bad in [
            "-1", "+1", "0.8", "101", "255", "256", "0000", "", " 8", "1:2",
        ] {
            assert!(volume(&format!("volume:{bad}")).is_none());
            assert!(start(&format!("gain:{bad}:rtc")).is_none());
        }
        for bad in [
            "media:play",
            "volume:20",
            "gain:15:media:play",
            "gain:90:gain:10:pcm",
        ] {
            assert!(start(bad).is_none());
        }
    }
}
