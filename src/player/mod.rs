//! Player assets and pairing instructions shared by both desktop builds.
//! The browser gets markup, styles and scripts in one HTTP request.

use crate::palette::{hex, Palette, Rgb, DEFAULT_ACCENT};

pub const PAIRING_HINT: &str =
    "Scan the QR code, then tap Start Stream.\nYour audio stays on your local network.";
pub const ICON_PATH: &str = "/anyspeaker.png";
pub const ICON: &[u8] = include_bytes!("../../assets/anyspeaker.png");
pub const HEADER_DARK: &[u8] = include_bytes!("../../assets/anyspeaker-panel.png");
pub const HEADER_LIGHT: &[u8] = include_bytes!("../../assets/anyspeaker-panel-light.png");
pub const OPUS: &[u8] = include_bytes!("../../assets/opus.wasm");
pub const OPUS_LICENSE: &[u8] = include_bytes!("../../assets/opus-LICENSE.txt");

/// The colours actually used by the PC, after desktop fallbacks are applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub accent: Rgb,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            dark: false,
            accent: DEFAULT_ACCENT,
        }
    }
}

impl From<Palette> for Theme {
    fn from(p: Palette) -> Self {
        Self {
            dark: p.dark,
            accent: p.accent,
        }
    }
}

impl Theme {
    fn scheme(self) -> &'static str {
        if self.dark {
            "dark"
        } else {
            "light"
        }
    }
}

// Older pages subscribe to the accent alone. Send new pages a single
// snapshot so the scheme and accent always change together.
#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub enum ThemeSubscription {
    #[default]
    Inactive,
    Accent(Rgb),
    Appearance(Theme),
}

impl ThemeSubscription {
    pub fn active(&self) -> bool {
        !matches!(self, Self::Inactive)
    }

    pub fn subscribe(&mut self, request: &str, current: Theme) -> Option<String> {
        if self.active() {
            return None;
        }
        self.send(match request {
            "theme" => Self::Accent(current.accent),
            "appearance" => Self::Appearance(current),
            _ => return None,
        })
    }

    pub fn update(&mut self, current: Theme) -> Option<String> {
        self.send(match self {
            Self::Inactive => return None,
            Self::Accent(_) => Self::Accent(current.accent),
            Self::Appearance(_) => Self::Appearance(current),
        })
    }

    fn send(&mut self, next: Self) -> Option<String> {
        if *self == next {
            return None;
        }
        *self = next;
        match next {
            Self::Inactive => None,
            Self::Accent(accent) => Some(format!("accent:{}", hex(accent))),
            Self::Appearance(theme) => Some(format!(
                "appearance:{}:{}",
                theme.scheme(),
                hex(theme.accent)
            )),
        }
    }
}

#[cfg(test)]
pub fn page(computer_name: &str) -> String {
    themed_page(computer_name, Theme::default())
}

pub fn themed_page(computer_name: &str, theme: Theme) -> String {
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
        .replace("{{accent}}", &hex(theme.accent))
        .replace("{{scheme}}", theme.scheme())
        .replace(
            "{{canvas}}",
            &hex(Palette::new(theme.dark, Some(theme.accent)).canvas),
        )
        .replace("{{computer_name}}", &computer_name);
    let mut page = String::new();
    for line in template.lines() {
        page.push_str(match line {
            "/* style.css */" => include_str!("style.css"),
            "/* theme.js */" => include_str!("theme.js"),
            "/* playout.js */" => include_str!("playout.js"),
            "/* lossless.js */" => include_str!("lossless.js"),
            "/* music.js */" => include_str!("music.js"),
            "/* ima.js */" => include_str!("ima.js"),
            "/* packets.js */" => include_str!("packets.js"),
            "/* worker.js */" => include_str!("worker.js"),
            "/* adaptive.js */" => include_str!("adaptive.js"),
            "/* webrtc.js */" => include_str!("webrtc.js"),
            "/* lockscreen.js */" => include_str!("lockscreen.js"),
            "/* now.js */" => include_str!("now.js"),
            "/* remote.js */" => include_str!("remote.js"),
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
        assert!(html.contains("Paired successfully <bdi>Studio-PC</bdi>"));
        assert!(!html.contains(r#"id="volume"#));
        assert!(!html.contains("Master Volume"));
        assert!(html.contains(r#"id="seek""#));
        assert!(!html.contains("PC audio will switch to this device."));
        assert!(!html.contains("Tries another connection if playback fails."));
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
        assert!(html.contains(r##"data-accent="#f58243""##));
        assert!(html.contains(include_str!("player.js")));
        assert!(html.contains(include_str!("pairing.js")));
        assert!(html.contains(include_str!("lockscreen.js")));
        assert!(html.contains(include_str!("now.js")));
    }

    #[test]
    fn desktop_theme_is_available_before_the_page_renders() {
        let html = themed_page(
            "{{accent}}",
            Theme {
                dark: true,
                accent: [0, 31, 255],
            },
        );
        assert!(html.contains(r##"data-accent="#001fff""##));
        assert!(html.contains(r#"data-scheme="dark""#));
        assert!(html.contains(r##"name="theme-color" content="#242321""##));
        assert!(html.contains(r#"name="color-scheme" content="dark""#));
        let light = page("Studio-PC");
        assert!(light.contains(r#"data-scheme="light""#));
        assert!(light.contains(r##"name="theme-color" content="#faf9f6""##));
        assert!(html.contains(r#"data-computer="{{accent}}""#));
        let (head, _) = html.split_once("<main>").unwrap();
        assert!(head.contains(include_str!("theme.js")));
        assert!(!head.contains("AccentColor") && !head.contains("--orange"));
    }

    #[test]
    fn computer_name_is_escaped_for_the_status_attribute() {
        let html = page("  A & \"B\"\n <studio>  ");
        assert!(html.contains(r#"data-computer="A &amp; &quot;B&quot; &lt;studio&gt;""#));
        assert!(html.contains("<bdi>A &amp; &quot;B&quot; &lt;studio&gt;</bdi>"));
    }
}
