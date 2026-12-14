//! Local connection help. Never display the secret path or contact a probe service.
use crate::protocol::PORT;
use std::net::SocketAddrV4;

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
    let firewall = "If access is blocked, limit any firewall rule to the listening device and the local network interface. The Linux archive includes an optional firewall helper.";
    format!("{progress}\n\n{firewall}\n\nPairing and Adaptive use TCP {PORT}. WebRTC also uses UDP {PORT}. Keep your firewall on. No router port forwarding is needed.")
}

#[test]
fn help_omits_the_private_path() {
    let link = "http://192.168.1.23:8090/private-token/?v=3";
    assert_eq!(address(link).unwrap().to_string(), "192.168.1.23:8090");
    assert!(address("http://example.com:8090").is_none());
    assert!(help(false).contains("QR code"));
    assert!(help(true).contains("Video"));
}
