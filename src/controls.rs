//! Isolate desktop media commands from capture, GTK and WebSocket heartbeats.
use crate::remote::{Action, Player, Target};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

fn action(msg: &str) -> Option<Action> {
    Some(match msg {
        "media:status" => Action::Status,
        "media:play" => Action::Play,
        "media:pause" => Action::Pause,
        "media:play-pause" => Action::PlayPause,
        "media:previous" => Action::Previous,
        "media:next" => Action::Next,
        _ => return None,
    })
}

#[derive(Default)]
pub struct Controls {
    worker: Option<Worker>,
    last_poll: Option<Instant>,
    last_command: Option<Instant>,
    pending_status: bool,
}

impl Controls {
    // The browser can see ICE connect before the PC has started capture.
    // Defer the initial status read, but never queue a button press.
    pub fn started(&mut self, target: Option<Target>) {
        if std::mem::take(&mut self.pending_status) {
            self.request("media:status", target, true);
        }
    }

    pub fn request(&mut self, msg: &str, target: Option<Target>, streaming: bool) {
        let Some(command) = action(msg) else { return };
        if !streaming {
            self.pending_status |= command == Action::Status;
            return;
        }
        let (last, interval) = if command == Action::Status {
            (&mut self.last_poll, 500)
        } else {
            (&mut self.last_command, 80)
        };
        if last.is_some_and(|time| time.elapsed() < Duration::from_millis(interval)) {
            return;
        }
        *last = Some(Instant::now());
        if self.worker.is_none() {
            self.worker = Worker::spawn();
        }
        if let Some(worker) = &self.worker {
            let _ = worker.commands.try_send((command, target));
        }
    }

    pub fn reply(&self) -> Option<String> {
        self.worker.as_ref()?.replies.try_recv().ok()
    }
}

// Only one pending command may wait behind a slow media player. Stopping
// drops both queues without waiting on the session bus or delaying the route.
struct Worker {
    commands: mpsc::SyncSender<(Action, Option<Target>)>,
    replies: mpsc::Receiver<String>,
    stopped: Arc<AtomicBool>,
}

impl Worker {
    fn spawn() -> Option<Self> {
        let (commands, requests) = mpsc::sync_channel::<(Action, Option<Target>)>(1);
        let (output, replies) = mpsc::sync_channel(2);
        let stopped = Arc::new(AtomicBool::new(false));
        let cancelled = stopped.clone();
        std::thread::Builder::new()
            .name("media-controls".into())
            .spawn(move || {
                let mut player = Player::default();
                while let Ok((command, target)) = requests.recv() {
                    if cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    let status = player.request(command, target.as_ref());
                    if let Ok(json) = serde_json::to_string(&status) {
                        let _ = output.try_send(format!("media:{json}"));
                    }
                }
            })
            .map_err(|error| eprintln!("Media controls unavailable: {error}"))
            .ok()?;
        Some(Self {
            commands,
            replies,
            stopped,
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiation_defers_status_and_drops_button_presses() {
        let mut controls = Controls::default();
        controls.request("media:next", None, false);
        assert!(!controls.pending_status);
        controls.request("media:status", None, false);
        controls.request("media:play", None, false);
        assert!(controls.pending_status);
        assert!(controls.last_command.is_none());
        assert!(controls.worker.is_none());
    }

    #[test]
    fn media_commands_are_an_allowlist() {
        assert_eq!(action("media:previous"), Some(Action::Previous));
        assert_eq!(action("media:pause"), Some(Action::Pause));
        for msg in [
            "play",
            "media:stop",
            "media:next:foo",
            "media:OpenUri",
            "media:quit",
            "media:play\n",
        ] {
            assert_eq!(action(msg), None);
        }
    }
}
