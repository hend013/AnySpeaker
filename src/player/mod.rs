//! Player assets and pairing instructions shared by both desktop builds.
//! The browser gets markup, styles and scripts in one HTTP request.

pub const PAIRING_HINT: &str =
    "Scan the QR code and tap Play in your browser.\nYour audio stays on your local network.";
pub const ICON_PATH: &str = "/anyspeaker.png";
pub const ICON: &[u8] = include_bytes!("../../assets/anyspeaker.png");
pub const OPUS: &[u8] = include_bytes!("../../assets/opus.wasm");
pub const OPUS_LICENSE: &[u8] = include_bytes!("../../assets/opus-LICENSE.txt");

pub fn page(mirrors_audio: bool, computer_name: &str) -> String {
    let hint = if mirrors_audio {
        "Audio will also play on your computer."
    } else {
        "PC audio will switch to this device."
    };
    let computer_name = computer_name
        .trim()
        .replace(char::is_control, "")
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let template = include_str!("index.html")
        .replace("{{output_hint}}", hint)
        .replace("{{computer_name}}", &computer_name);
    let mut page = String::new();
    for line in template.lines() {
        page.push_str(match line {
            "/* style.css */" => include_str!("style.css"),
            "/* playout.js */" => include_str!("playout.js"),
            "/* lossless.js */" => include_str!("lossless.js"),
            "/* music.js */" => include_str!("music.js"),
            "/* ima.js */" => include_str!("ima.js"),
            "/* adaptive.js */" => include_str!("adaptive.js"),
            "/* webrtc.js */" => include_str!("webrtc.js"),
            "/* player.js */" => include_str!("player.js"),
            _ => line,
        });
        page.push('\n');
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{TITLE, WS_PROTOCOL};

    #[test]
    fn embedded_page_has_no_unresolved_assets() {
        let html = page(false, "Studio-PC");
        assert!(html.contains("PC audio will switch to this device."));
        assert!(html.contains(r#"data-computer="Studio-PC""#));
        assert!(page(true, "Studio-PC").contains("Audio will also play on your computer."));
        assert!(!html.contains("{{output_hint}}"));
        assert!(!html.contains(".js */") && !html.contains(".css */"));
        assert_eq!(html.matches(ICON_PATH).count(), 2);
        assert!(html.contains(&format!("<h1>{TITLE}</h1>")));
        assert!(html.contains(&format!("<title>{TITLE}</title>")));
        assert!(html.contains(&format!("'{WS_PROTOCOL}'")));
        assert!(html.contains(include_str!("style.css")));
        assert!(html.contains(include_str!("player.js")));
    }

    #[test]
    fn computer_name_is_escaped_for_the_status_attribute() {
        let html = page(true, "  A & \"B\"\n <studio>  ");
        assert!(html.contains(r#"data-computer="A &amp; &quot;B&quot; &lt;studio&gt;""#));
    }
}
