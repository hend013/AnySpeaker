//! Exercise the actual player in a disposable headless browser on loopback.
//! Shared by the GTK and portable integration tests.
use std::{
    io::{ErrorKind, Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command},
    time::Duration,
};

pub struct Probe {
    reporter: TcpListener,
    profile: PathBuf,
    browser: Option<Child>,
}

impl Probe {
    pub fn new() -> Self {
        let reporter = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        reporter.set_nonblocking(true).unwrap();
        Self {
            reporter,
            profile: std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()),
            browser: None,
        }
    }

    pub fn page(&self, page: String, tcp_only: bool) -> String {
        page + &include_str!("../tests/browser-pair.html")
            .replace("REPORTER", &self.reporter.local_addr().unwrap().to_string())
            .replace("TCP_ONLY", if tcp_only { "true" } else { "false" })
    }

    pub fn launch(&mut self, link: &str) {
        self.launch_with_autoplay(link, true);
    }

    pub fn launch_with_autoplay(&mut self, link: &str, allowed: bool) {
        assert!(link.starts_with("http://127.0.0.1:"));
        let browser =
            Command::new(std::env::var("ANYSPEAKER_CHROME").expect("Set ANYSPEAKER_CHROME"))
                .args([
                    "--headless",
                    "--mute-audio",
                    "--password-store=basic",
                    "--disable-gpu",
                    "--no-first-run",
                    "--disable-background-networking",
                    if allowed {
                        "--autoplay-policy=no-user-gesture-required"
                    } else {
                        "--autoplay-policy=document-user-activation-required"
                    },
                ])
                // A test in the extracted bundle must launch the system browser
                // against its own libraries and settings.
                .env_remove("LD_LIBRARY_PATH")
                .env_remove("GIO_MODULE_DIR")
                .env_remove("GSETTINGS_SCHEMA_DIR")
                .env_remove("GDK_PIXBUF_MODULE_FILE")
                .arg(format!("--user-data-dir={}", self.profile.display()))
                .arg(link)
                .spawn()
                .unwrap();
        self.browser = Some(browser);
    }

    pub fn received(&self) -> bool {
        let mut socket = match self.reporter.accept() {
            Ok((socket, _)) => socket,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return false,
            Err(error) => panic!("Browser probe failed: {error}"),
        };
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .unwrap();
        let mut header = [0; 14];
        if socket.read_exact(&mut header).is_err() || &header != b"GET /received " {
            return false;
        }
        let _ = socket.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        true
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        if let Some(browser) = self.browser.as_mut() {
            let _ = browser.kill();
            let _ = browser.wait();
            let _ = std::fs::remove_dir_all(&self.profile);
        }
    }
}
