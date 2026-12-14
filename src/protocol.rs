//! Wire format and playback settings shared by both desktop front ends.
use crate::Result;

// TCP serves the player and Adaptive audio. WebRTC binds UDP on the
// same address and port number at playback time only.
pub const PORT: u16 = 8090;
pub const TITLE: &str = "AnySpeaker";
pub const PROJECT: &str = "https://github.com/hend013/AnySpeaker";
pub const APP_ID: &str = env!("CARGO_PKG_NAME");
pub const WS_PROTOCOL: &str = "anyspeaker-v3";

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
}
