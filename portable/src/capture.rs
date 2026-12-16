use crate::{audio::Pipeline, Result};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    thread,
    time::Instant,
};
use tokio::sync::{broadcast, oneshot};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Options {
    pub direct: bool,
}

impl Options {
    pub fn name(self) -> &'static str {
        if self.direct {
            "PipeWire"
        } else {
            "PulseAudio"
        }
    }
}

pub type Recorder = fn(Input, &AtomicBool, Options) -> Result<()>;

struct Block {
    samples: [f32; 960],
    captured: Instant,
}

// Both native recorders already produce 10 ms blocks of stereo at 48 kHz.
// Each subscriber gets a reference and a bounded queue of its own.
const BACKLOG: usize = 4;
pub struct Input {
    sender: broadcast::Sender<Arc<Block>>,
    pool: [Option<Arc<Block>>; BACKLOG + 1],
    next: usize,
}

impl Input {
    pub fn push(&mut self, samples: [f32; 960]) -> Result<()> {
        // Reuse the pooled block once all live listeners have consumed it.
        // A worker stalled on encoding may still hold a reference.
        let block = Block {
            samples,
            captured: Instant::now(),
        };
        let slot = &mut self.pool[self.next];
        self.next = (self.next + 1) % (BACKLOG + 1);
        if let Some(available) = slot.as_mut().and_then(Arc::get_mut) {
            *available = block;
        } else {
            *slot = Some(Arc::new(block));
        }
        self.sender
            .send(slot.as_ref().unwrap().clone())
            .map(|_| ())
            .map_err(|_| "Listener disconnected".into())
    }
}

#[derive(Default)]
pub struct Engine(Mutex<Weak<Source>>);

struct Source {
    input: broadcast::WeakSender<Arc<Block>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<Result<()>>>,
}

// A receiver keeps the recorder's broadcast channel alive between listeners.
// The replacement subscribes at the live edge, never to this queued audio.
pub struct Subscription {
    source: Arc<Source>,
    rx: broadcast::Receiver<Arc<Block>>,
}

impl Subscription {
    fn join(source: Arc<Source>) -> Option<Self> {
        let rx = source.input.upgrade()?.subscribe();
        Some(Self { source, rx })
    }

    pub fn release(self) -> Result<()> {
        if let Some(mut last) = Arc::into_inner(self.source) {
            last.finish()?;
        }
        Ok(())
    }
}

impl Source {
    fn finish(&mut self) -> Result<()> {
        if let Some(worker) = self.worker.take() {
            self.stop.store(true, Ordering::Release);
            worker.thread().unpark();
            return worker.join().map_err(|_| "Recorder stopped")?;
        }
        Ok(())
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

impl Engine {
    // A preset switch can borrow a live route but must never create one.
    pub fn hold(&self) -> Option<Subscription> {
        Subscription::join(self.0.lock().unwrap().upgrade()?)
    }

    // Capture settings cannot change until the last listener exits.
    pub fn run(
        &self,
        recorder: Recorder,
        mut pipeline: Pipeline,
        mut stop: oneshot::Receiver<()>,
        options: Options,
    ) -> Result<()> {
        if stop.try_recv() != Err(oneshot::error::TryRecvError::Empty) {
            return Ok(());
        }
        let mut subscription = {
            let mut registry = self.0.lock().unwrap();
            if let Some(active) = registry.upgrade() {
                Subscription::join(active).ok_or("Capture ended")?
            } else {
                let (tx, rx) = broadcast::channel(BACKLOG);
                let input = tx.downgrade();
                let cancel = Arc::new(AtomicBool::new(false));
                let flag = cancel.clone();
                let worker = thread::spawn(move || {
                    let feed = Input {
                        sender: tx,
                        pool: Default::default(),
                        next: 0,
                    };
                    recorder(feed, &flag, options)
                });
                let active = Arc::new(Source {
                    input,
                    stop: cancel,
                    worker: Some(worker),
                });
                *registry = Arc::downgrade(&active);
                Subscription { source: active, rx }
            }
        };
        // Encoding stays on this listener's blocking worker. A stalled
        // codec cannot slow the recorder or any other listener.
        let result = tokio::runtime::Handle::current().block_on(async {
            loop {
                tokio::select! {
                    biased;
                    _ = &mut stop => break,
                    block = subscription.rx.recv() => match block {
                        Ok(block) => pipeline.push(&block.samples, 2, 48_000, block.captured)?,
                        Err(broadcast::error::RecvError::Lagged(n)) => pipeline.missed(n),
                        Err(broadcast::error::RecvError::Closed) => return Err("Capture ended".into()),
                    }
                }
            }
            Ok(())
        });
        // Wait for the last output to be restored before signalling idle.
        subscription.release()?;
        result
    }
}

// Wake the recorder on EOF, read failure or panic. A notification can arrive
// before JoinHandle::is_finished() becomes true, so publish our own flag.
struct ReaderDone<'a> {
    done: &'a AtomicBool,
    recorder: thread::Thread,
}

impl Drop for ReaderDone<'_> {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        self.recorder.unpark();
    }
}

pub fn run(mut input: Input, stop: &AtomicBool, options: Options) -> Result<()> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    let mut warnings = Vec::new();
    let route = crate::route::Route::new(&mut warnings)?;
    let mut recorder = if options.direct {
        let mut command = Command::new("pw-record");
        command.args([
            "--raw",
            "--format=f32",
            "--rate=48000",
            "--channels=2",
            "--latency=10ms",
            "--target",
            route.sink(),
            "--properties",
            "{ stream.capture.sink = true node.dont-reconnect = true }",
            "-",
        ]);
        command
    } else {
        let mut command = Command::new("parec");
        command.args([
            "--raw",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=10",
            "--device",
            &route.monitor(),
        ]);
        command
    };
    let mut child = recorder
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start {} capture: {e}", options.name()))?;
    let mut audio = child.stdout.take().unwrap();
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        let notify = ReaderDone {
            done: &done,
            recorder: thread::current(),
        };
        let worker = scope.spawn(move || -> Result<()> {
            let _notify = notify;
            let mut bytes = [0u8; 480 * 8];
            loop {
                audio.read_exact(&mut bytes).map_err(|e| e.to_string())?;
                let samples: [f32; 960] = std::array::from_fn(|i| {
                    f32::from_le_bytes(bytes[4 * i..4 * i + 4].try_into().unwrap())
                });
                input.push(samples)?;
            }
        });
        while !stop.load(Ordering::Acquire) && !done.load(Ordering::Acquire) {
            thread::park();
        }
        let _ = child.kill();
        let _ = child.wait();
        let result = worker.join().map_err(|_| "Audio worker failed")?;
        if stop.load(Ordering::Acquire) {
            Ok(())
        } else {
            result
        }
    });
    drop(route);
    if warnings.is_empty() {
        result
    } else {
        Err(warnings.join(" "))
    }
}
