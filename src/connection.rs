//! Local pairing links and connection help. Keep the secret path out of help text.
use crate::protocol::PORT;
use std::net::{SocketAddr, SocketAddrV4};

// Keep the QR code and clipboard on the same explicit HTTP origin as the player.
pub fn pairing_link(local: SocketAddr, path: &str) -> (String, String) {
    let origin = format!("http://{local}");
    let link = format!("{origin}{}/?v=3", path.trim_end_matches('/'));
    (origin, link)
}

pub fn address(link: &str) -> Option<SocketAddrV4> {
    link.strip_prefix("http://")?
        .split('/')
        .next()?
        .parse()
        .ok()
}

pub fn help(opened: bool) -> String {
    let progress = if opened {
        "This app received a request for the current player page. If playback stalls, select Video on your phone to try audio over TCP only."
    } else {
        "No request for the current player page yet. Scan the new QR code on the same trusted network. Guest Wi-Fi, device isolation or a VPN can prevent pairing."
    };
    let firewall = "Use your firewall settings to allow only the devices you trust. The Linux archive includes a helper for individual devices.";
    format!("{progress}\n\n{firewall}\n\nPairing and Adaptive use TCP {PORT}. WebRTC also uses UDP {PORT}. Keep your firewall on. No router port forwarding is needed.")
}

#[test]
fn pairing_links_always_include_the_http_scheme() {
    let local = SocketAddr::from(([192, 168, 1, 23], PORT));
    for path in ["/private-token/", "/private-token"] {
        let (origin, link) = pairing_link(local, path);
        assert_eq!(origin, "http://192.168.1.23:8090");
        assert_eq!(link, "http://192.168.1.23:8090/private-token/?v=3");
    }
}

#[test]
fn help_omits_the_private_path() {
    let link = "http://192.168.1.23:8090/private-token/?v=3";
    assert_eq!(address(link).unwrap().to_string(), "192.168.1.23:8090");
    assert!(address("http://example.com:8090").is_none());
    assert!(help(false).contains("QR code"));
    assert!(help(true).contains("Video"));
}
