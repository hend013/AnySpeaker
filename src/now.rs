//! One desktop media feed, regardless of the number of listeners.
//! Only the latest snapshot is retained. Neither discovery nor artwork
//! loading runs on the UI, WebSocket or audio threads.
use crate::{
    cover,
    remote::{Player, Target, Track},
};
use std::{
    future::{pending, Future},
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

pub const LABEL: &str = "Share now playing information";
pub const HINT: &str =
    "Shows titles and lets listeners seek.\nThe PC may fetch covers online. On at launch.";

pub struct Sharing {
    enabled: bool,
    worker: Option<Worker>,
}

impl Default for Sharing {
    fn default() -> Self {
        Self {
            enabled: true,
            worker: None,
        }
    }
}

impl Sharing {
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            // Closing the receiver invalidates the whole feed, including
            // in-flight artwork and queued seeks, even on a fast off/on.
            self.worker = None;
        }
    }

    pub fn refresh(&mut self, requested: bool) {
        if !self.enabled || !requested {
            self.worker = None;
        } else if self.worker.is_none() {
            self.worker = Worker::start();
        }
    }

    pub fn target(&self) -> Option<Target> {
        self.worker
            .as_ref()?
            .view
            .borrow()
            .as_ref()
            .map(|s| s.target.clone())
    }

    // The caller verifies ownership of a currently streaming socket.
    pub fn seek(&mut self, message: &str) {
        let Some((id, ms)) = parse_seek(message) else {
            return;
        };
        let Some(worker) = &mut self.worker else {
            return;
        };
        if worker
            .last_seek
            .is_some_and(|at| at.elapsed() < Duration::from_millis(120))
        {
            return;
        }
        let view = worker.view.borrow();
        let Some(snapshot) = view.as_ref() else {
            return;
        };
        if snapshot.id == id
            && snapshot.seek_limit.is_some_and(|end| ms <= end)
            && worker.seeks.try_send((id.to_owned(), ms)).is_ok()
        {
            worker.last_seek = Some(Instant::now());
        }
    }
}

fn parse_seek(message: &str) -> Option<(&str, u64)> {
    let (id, position) = message.strip_prefix("media:seek:")?.split_once(':')?;
    if id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || position.len() > 16
        || !position.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((id, position.parse().ok()?))
}

// Each page subscribes on its pairing socket. Send a single cover per track
// and never retransmit it with routine position updates.
#[derive(Default)]
pub struct Subscription {
    pub requested: bool,
    sent: Option<Arc<Snapshot>>,
    covered: bool,
}

impl Subscription {
    pub fn restart(&mut self) {
        self.sent = None;
        self.covered = false;
    }

    pub fn next(&mut self, sharing: &Sharing, streaming: bool) -> Option<String> {
        let view = sharing
            .worker
            .as_ref()
            .filter(|_| self.requested && streaming)
            .and_then(|worker| worker.view.borrow().clone());
        let Some(snapshot) = view else {
            return self.sent.take().map(|_| "now:null".to_owned());
        };
        if self.sent.as_ref().is_none_or(|last| last.id != snapshot.id) {
            self.covered = false;
        }
        if self
            .sent
            .as_ref()
            .is_none_or(|last| !Arc::ptr_eq(last, &snapshot))
        {
            let message = snapshot.message.clone();
            self.sent = Some(snapshot);
            return Some(message);
        }
        if !self.covered {
            let cover = snapshot.cover.as_ref()?;
            self.covered = true;
            return Some(cover.to_string());
        }
        None
    }
}

struct Snapshot {
    target: Target,
    id: String,
    message: String,
    seek_limit: Option<u64>,
    cover: Option<Arc<str>>,
}

impl Snapshot {
    fn new(track: &Track, id: &str, cover: Option<Arc<str>>) -> Self {
        // Explicit allowlist. The original file, URL, MPRIS object paths and
        // D-Bus identifiers never become part of the browser protocol.
        let info = serde_json::json!({
            "id": id, "title": track.title, "artist": track.artist,
            "album": track.album, "source": track.source,
            "positionMs": track.position_ms, "durationMs": track.duration_ms,
            "rate": track.rate, "playing": track.playing, "paused": track.paused,
            "canSeek": track.can_seek,
        });
        Self {
            target: track.target(),
            id: id.to_owned(),
            message: format!("now:{info}"),
            seek_limit: track.duration_ms.filter(|_| track.can_seek),
            cover,
        }
    }
}

type View = Option<Arc<Snapshot>>;
struct Worker {
    view: watch::Receiver<View>,
    seeks: mpsc::Sender<(String, u64)>,
    last_seek: Option<Instant>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (publish, view) = watch::channel(None);
        let (seeks, requests) = mpsc::channel(1);
        std::thread::Builder::new()
            .name("now-playing".into())
            .spawn(move || {
                if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .max_blocking_threads(2)
                    .build()
                {
                    runtime.block_on(watch_player(publish, requests));
                    runtime.shutdown_background();
                }
            })
            .ok()?;
        Some(Self {
            view,
            seeks,
            last_seek: None,
        })
    }
}

async fn watch_player(publish: watch::Sender<View>, mut seeks: mpsc::Receiver<(String, u64)>) {
    let mut player = Player::default();
    let mut tick = tokio::time::interval(Duration::from_millis(850));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut previous: Option<Track> = None;
    let mut id = String::new();
    let mut image = None;
    let mut loading: Pin<Box<dyn Future<Output = Option<String>>>> = Box::pin(pending());
    loop {
        tokio::select! {
            biased;
            _ = publish.closed() => return,
            Some((key, ms)) = seeks.recv() => {
                if key != id { continue; }
                if let Some(current) = &previous {
                    current.seek(ms);
                }
            }
            result = &mut loading => {
                loading = Box::pin(pending());
                image = result.map(|data| Arc::<str>::from(format!("cover:{id}:{data}")));
                // Re-read the player before sending a potentially slow cover.
            }
            _ = tick.tick() => {}
        }
        let current = player.now_playing(previous.as_ref());
        if publish.is_closed() {
            return;
        }
        if let Some(track) = &current {
            if previous.as_ref().is_none_or(|old| !old.same_track(track)) {
                id = uuid::Uuid::new_v4().simple().to_string();
                image = None;
                loading = match track.art_url.clone() {
                    Some(uri) => Box::pin(cover::thumbnail(uri)),
                    None => Box::pin(pending()),
                };
            }
            let _ = publish.send(Some(Arc::new(Snapshot::new(track, &id, image.clone()))));
        } else if previous.is_some() {
            loading = Box::pin(pending());
            image = None;
            id.clear();
            let _ = publish.send(None);
        }
        previous = current;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharing_starts_enabled_but_waits_for_a_streaming_subscriber() {
        let mut sharing = Sharing::default();
        assert!(sharing.enabled());
        sharing.refresh(false);
        assert!(sharing.worker.is_none());

        sharing.set_enabled(false);
        sharing.refresh(true);
        assert!(!sharing.enabled());
        assert!(sharing.worker.is_none());
    }

    #[test]
    fn seek_accepts_only_a_track_key_and_absolute_milliseconds() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            parse_seek(&format!("media:seek:{id}:12500")),
            Some((id, 12500))
        );
        for value in ["", "-1", "+10", "1.5", "0:next", " 2", "10000000000000000"] {
            assert!(parse_seek(&format!("media:seek:{id}:{value}")).is_none());
        }
        assert!(parse_seek("media:seek:/org/foo:1").is_none());
    }
}
