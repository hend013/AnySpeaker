//! Only the desktop MPRIS player can supply an artwork location. Never
//! accept a URL or path from a listener, or give one to the browser.
use crate::artwork;
use reqwest::{redirect, Client, Url};
use std::{net::IpAddr, sync::Arc, time::Duration};

pub async fn thumbnail(uri: Arc<str>) -> Option<String> {
    if uri.starts_with("file:") || uri.starts_with("data:") {
        return tokio::task::spawn_blocking(move || artwork::thumbnail(&uri))
            .await
            .ok()?;
    }
    let bytes = tokio::time::timeout(Duration::from_secs(6), fetch(&uri))
        .await
        .ok()??;
    tokio::task::spawn_blocking(move || artwork::encode(&bytes))
        .await
        .ok()?
}

fn online_url(uri: &str) -> Option<Url> {
    if uri.len() > 8192 || uri.chars().any(char::is_control) {
        return None;
    }
    let url = Url::parse(uri).ok()?;
    let domain = url.domain()?.trim_end_matches('.');
    (url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty()
        && url.password().is_none()
        && domain.contains('.')
        && !domain.ends_with(".local")
        && !domain.ends_with(".localhost"))
    .then_some(url)
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
                )
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

async fn fetch(uri: &str) -> Option<Vec<u8>> {
    let url = online_url(uri)?;
    let host = url.domain()?;
    // Pin the checked addresses for the actual TLS connection. Never follow
    // redirects or use local proxy credentials, cookies or ambient headers.
    let addresses: Vec<_> = tokio::net::lookup_host((host, 443))
        .await
        .ok()?
        .filter(|a| public_ip(a.ip()))
        .take(8)
        .collect();
    if addresses.is_empty() {
        return None;
    }
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(redirect::Policy::none())
        .resolve_to_addrs(host, &addresses)
        .build()
        .ok()?;
    let mut response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "image/jpeg, image/png")
        .send()
        .await
        .ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > artwork::MAX_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > artwork::MAX_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_artwork() {
        assert!(online_url("https://i.scdn.co/image/cover").is_some());
        for uri in [
            "http://example.com/image",
            "https://user@example.com/a",
            "file:///foo",
            "https://127.1/a",
            "https://example.com:8090/image",
            "https://localhost/a",
            "https://box.local./a",
            "https://[::1]/a",
        ] {
            assert!(online_url(uri).is_none());
        }
        for ip in [
            "127.0.0.1",
            "10.2.3.4",
            "192.168.1.2",
            "172.16.0.1",
            "169.254.169.254",
            "100.77.88.1",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::ffff:10.1.2.3",
            "fe80::1",
            "fc02::1",
            "2001:db8::1",
            "2002:c0a8:1::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(public_ip(ip.parse().unwrap()));
        }
    }
}
