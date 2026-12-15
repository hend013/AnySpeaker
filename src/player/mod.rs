//! Player assets and pairing instructions shared by both desktop builds.
//! The browser gets markup, styles and scripts in one HTTP request.

pub const PAIRING_HINT: &str =
    "Scan the QR code to start listening.\nYour audio stays on your local network.";
pub const ICON_PATH: &str = "/anyspeaker.png";
pub const ICON: &[u8] = include_bytes!("../../assets/anyspeaker.png");
pub const HEADER_DARK: &[u8] = include_bytes!("../../assets/anyspeaker-panel.png");
pub const HEADER_LIGHT: &[u8] = include_bytes!("../../assets/anyspeaker-panel-light.png");
pub const OPUS: &[u8] = include_bytes!("../../assets/opus.wasm");
pub const OPUS_LICENSE: &[u8] = include_bytes!("../../assets/opus-LICENSE.txt");

#[cfg(test)]
pub fn page(computer_name: &str) -> String {
    themed_page(computer_name, crate::palette::DEFAULT_ACCENT)
}

pub fn themed_page(computer_name: &str, accent: [u8; 3]) -> String {
    let computer_name = computer_name
        .trim()
        .replace(char::is_control, "")
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let template = include_str!("index.html")
        .replace("{{header_light}}", &gio::glib::base64_encode(HEADER_LIGHT))
        .replace("{{header_dark}}", &gio::glib::base64_encode(HEADER_DARK))
        .replace("{{accent}}", &crate::palette::hex(accent))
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
            "/* lockscreen.js */" => include_str!("lockscreen.js"),
            "/* now.js */" => include_str!("now.js"),
            "/* remote.js */" => include_str!("remote.js"),
            "/* theme.js */" => include_str!("theme.js"),
            "/* player.js */" => include_str!("player.js"),
            "/* pairing.js */" => include_str!("pairing.js"),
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
        let html = page("Studio-PC");
        assert!(html.contains("PC audio will switch to this device."));
        assert!(html.contains(r#"data-computer="Studio-PC""#));
        assert!(!html.contains(".js */") && !html.contains(".css */"));
        assert_eq!(html.matches(ICON_PATH).count(), 2);
        for logo in [HEADER_LIGHT, HEADER_DARK] {
            assert!(html.contains(&format!(
                "data:image/png;base64,{}",
                gio::glib::base64_encode(logo)
            )));
        }
        assert!(html.contains(&format!("<h1>{TITLE}</h1>")));
        assert!(html.contains(&format!("<title>{TITLE}</title>")));
        assert!(html.contains(&format!("'{WS_PROTOCOL}'")));
        assert!(html.contains(include_str!("style.css")));
        assert!(html.contains(include_str!("theme.js")));
        assert!(html.contains(r##"data-accent="#f58243""##));
        assert!(html.contains(include_str!("player.js")));
        assert!(html.contains(include_str!("pairing.js")));
        assert!(html.contains(include_str!("lockscreen.js")));
        assert!(html.contains(include_str!("now.js")));
    }

    #[test]
    fn desktop_accent_is_a_separate_rgb_attribute() {
        let html = themed_page("{{accent}}", [0, 31, 255]);
        assert!(html.contains(r##"data-accent="#001fff""##));
        assert!(html.contains(r#"data-computer="{{accent}}""#));
    }

    #[test]
    fn computer_name_is_escaped_for_the_status_attribute() {
        let html = page("  A & \"B\"\n <studio>  ");
        assert!(html.contains(r#"data-computer="A &amp; &quot;B&quot; &lt;studio&gt;""#));
    }
}
