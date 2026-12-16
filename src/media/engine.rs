//! A capture stream produces one 48 kHz stereo clock. Branches share both
//! that clock and reference-counted buffers. No listener can block the source.
use super::{speaker_eq, Level, Pipeline};
use crate::{protocol, Result};
use gst::prelude::*;
use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;

const FORMAT: &str =
    "audio/x-raw,format=F32LE,layout=interleaved,rate=48000,channels=2,channel-mask=(bitmask)0x3";

// Leave room for the next audio packet before each 50 ms spectrum update.
pub const CHECK_INTERVAL: Duration = Duration::from_millis(35);

#[derive(Default)]
pub struct Engine(Mutex<Vec<Weak<Encoder>>>);

struct Source {
    pipeline: gst::Pipeline,
    outputs: Arc<Mutex<Vec<gst_app::AppSrc>>>,
    clock: gst::Caps,
}

#[derive(Clone, Copy)]
struct Timing {
    at: Instant,
    interval: Duration,
}

impl Source {
    fn new(input: &str) -> Result<Self> {
        gst::init().map_err(|e| e.to_string())?;
        let epoch = protocol::epoch();
        let desc = format!("{input} ! audio/x-raw,format=F32LE ! audioconvert ! audioresample ! {FORMAT} ! appsink name=raw sync=false");
        let pipeline = gst::parse::launch(&desc)
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "Expected capture pipeline")?;
        let sink = pipeline
            .by_name("raw")
            .and_then(|e| e.downcast::<gst_app::AppSink>().ok())
            .ok_or("Missing capture sink")?;
        // The callback pulls every sample. No one reads GstBaseSink's preview.
        sink.set_enable_last_sample(false);
        let source = Self {
            pipeline,
            outputs: Default::default(),
            clock: gst::Caps::builder("timestamp/x-anyspeaker-capture").build(),
        };
        let outputs = source.outputs.clone();
        let clock = source.clock.clone();
        let mut previous = None;
        let pipeline = source.pipeline.downgrade();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let now = Instant::now();
                    let mut buffer = sample.buffer_owned().ok_or(gst::FlowError::Error)?;
                    let age = buffer
                        .pts()
                        .and_then(|pts| {
                            let segment = sample.segment()?.downcast_ref::<gst::ClockTime>()?;
                            let start = segment.to_running_time(pts)?;
                            pipeline
                                .upgrade()?
                                .current_running_time()?
                                .checked_sub(start)
                        })
                        .or_else(|| buffer.duration())
                        .unwrap_or_default();
                    // Carry first-sample time across pipelines and across listener joins.
                    let elapsed = now.duration_since(epoch);
                    let pts = elapsed.saturating_sub(Duration::from_nanos(age.nseconds()));
                    drop(sample);
                    let writable = buffer.make_mut();
                    writable.set_pts(gst::ClockTime::from_nseconds(pts.as_nanos() as u64));
                    let interval = previous.replace(now).map(|last| {
                        gst::ClockTime::from_nseconds(now.duration_since(last).as_nanos() as u64)
                    });
                    gst::meta::ReferenceTimestampMeta::add(
                        writable,
                        &clock,
                        gst::ClockTime::from_nseconds(elapsed.as_nanos() as u64),
                        interval,
                    );
                    // Transfer ownership to the final bounded appsrc queue. Only
                    // additional encoders need a reference to these float samples.
                    if let Some((last, others)) = outputs.lock().unwrap().split_last() {
                        for input in others {
                            let _ = input.push_buffer(buffer.clone());
                        }
                        let _ = last.push_buffer(buffer);
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        source
            .pipeline
            .set_state(gst::State::Playing)
            .map_err(|e| e.to_string())?;
        Ok(source)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[derive(Clone, PartialEq)]
pub struct Format {
    pub native: bool,
    pub eq: bool,
    pub video: bool,
    pub mode: String,
}

struct Encoder {
    format: Format,
    gain: Level,
    pipeline: Pipeline,
    input: gst_app::AppSrc,
    source: Arc<Source>,
    packets: broadcast::Sender<Arc<Output>>,
    status: Mutex<Status>,
}

#[derive(Default)]
struct Status {
    low_power: bool,
    updated: Option<Instant>,
    levels: Option<([u8; 40], Instant)>,
    error: Option<String>,
}

impl Drop for Encoder {
    fn drop(&mut self) {
        self.source
            .outputs
            .lock()
            .unwrap()
            .retain(|e| *e != self.input);
    }
}

enum Data {
    Adaptive(gst::MappedBuffer<gst::buffer::Readable>),
    Opus(Arc<[u8]>),
}

pub struct Output {
    data: Data,
    pub ready: Instant,
    pub first: Instant,
    pub source_interval: Duration,
    pub encoding: Duration,
    pub frames: u32,
    before: u64,
}

impl Output {
    pub fn bytes(&self) -> &[u8] {
        match &self.data {
            Data::Adaptive(bytes) => bytes,
            Data::Opus(bytes) => bytes,
        }
    }

    pub fn opus(&self) -> Arc<[u8]> {
        let Data::Opus(bytes) = &self.data else {
            unreachable!("WebRTC requires Opus")
        };
        bytes.clone()
    }
}

impl Encoder {
    fn new(source: Arc<Source>, format: Format, level: u8) -> Result<Self> {
        let mut input = format!("appsrc name=shared is-live=true format=time block=false max-buffers=8 max-bytes=0 leaky-type=downstream caps=\"{FORMAT}\"");
        if format.eq {
            input = speaker_eq(&input);
        }
        let gain = Level::default();
        gain.set(level);
        let pipeline = Pipeline::create(&input, &format.mode, format.video, gain.clone(), true)?;
        let input = pipeline
            .pipeline
            .by_name("shared")
            .and_then(|e| e.downcast::<gst_app::AppSrc>().ok())
            .ok_or("Missing encoder input")?;
        let mode = format.mode.clone();
        let rtc = protocol::opus_bitrate(&mode).is_some();
        let (packets, _) = broadcast::channel(if rtc {
            4
        } else if format.video {
            8
        } else {
            32
        });
        let tx = packets.clone();
        // Match the final input contributing to each packet, even if another
        // branch is several buffers ahead. No queue intervenes between this
        // pad and the encoder. Preserve the worst raw interval within a packet.
        let timing = Arc::new(Mutex::new(Timing {
            at: Instant::now(),
            interval: Duration::ZERO,
        }));
        let observed = timing.clone();
        let clock = source.clock.clone();
        input
            .static_pad("src")
            .ok_or("Missing source pad")?
            .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if let Some(stamp) = info.buffer().and_then(|b| {
                    b.iter_meta::<gst::meta::ReferenceTimestampMeta>()
                        .find(|m| m.reference() == clock.as_ref())
                }) {
                    let mut timing = observed.lock().unwrap();
                    timing.at =
                        protocol::epoch() + Duration::from_nanos(stamp.timestamp().nseconds());
                    if let Some(interval) = stamp.duration() {
                        timing.interval = timing
                            .interval
                            .max(Duration::from_nanos(interval.nseconds()));
                    }
                }
                gst::PadProbeReturn::Ok
            })
            .ok_or("Could not track audio timing")?;
        let mut frames = 0;
        pipeline.endpoint.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let buffer = sample.buffer_owned().ok_or(gst::FlowError::Error)?;
                    if buffer.flags().contains(gst::BufferFlags::HEADER) {
                        return Ok(gst::FlowSuccess::Ok);
                    }
                    let ready = Instant::now();
                    let t = {
                        let mut current = timing.lock().unwrap();
                        let snapshot = *current;
                        current.interval = Duration::ZERO;
                        snapshot
                    };
                    let first = buffer
                        .pts()
                        .and_then(|pts| {
                            protocol::epoch().checked_add(Duration::from_nanos(pts.nseconds()))
                        })
                        .filter(|&time| time <= ready)
                        .unwrap_or(t.at);
                    let data = buffer
                        .into_mapped_buffer_readable()
                        .map_err(|_| gst::FlowError::Error)?;
                    let (data, count) = if rtc {
                        (Data::Opus(Arc::from(data.as_slice())), 480)
                    } else {
                        let count = protocol::sample_frames(&mode, &data)
                            .map_err(|_| gst::FlowError::Error)?;
                        (Data::Adaptive(data), count)
                    };
                    let _ = tx.send(Arc::new(Output {
                        data,
                        first,
                        ready,
                        frames: count,
                        before: frames,
                        source_interval: t.interval,
                        encoding: ready.saturating_duration_since(t.at),
                    }));
                    frames += u64::from(count);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        source.outputs.lock().unwrap().push(input.clone());
        Ok(Self {
            format,
            gain,
            pipeline,
            input,
            source,
            packets,
            status: Default::default(),
        })
    }

    fn check(&self, low_power: bool) -> Result<Option<([u8; 40], Instant)>> {
        let mut status = self.status.lock().unwrap();
        if let Some(error) = &status.error {
            return Err(error.clone());
        }
        if low_power != status.low_power {
            let pipeline = &self.pipeline.pipeline;
            if let Some(fft) = pipeline.by_name("analyser") {
                fft.set_property(
                    "interval",
                    if low_power {
                        200_000_000u64
                    } else {
                        50_000_000
                    },
                );
            }
            if let Some(opus) = pipeline.by_name("encoder") {
                opus.set_property("complexity", if low_power { 4i32 } else { 7 });
            }
            status.low_power = low_power;
        }
        if status
            .updated
            .is_none_or(|at| at.elapsed() >= CHECK_INTERVAL)
        {
            status.updated = Some(Instant::now());
            if let Some(bus) = self.source.pipeline.bus() {
                while let Some(msg) = bus.pop() {
                    if let gst::MessageView::Error(e) = msg.view() {
                        let error = e.error().to_string();
                        status.error = Some(error.clone());
                        return Err(error);
                    }
                }
            }
            match self.pipeline.check() {
                Ok(Some(values)) => status.levels = Some((values, Instant::now())),
                Ok(None) => {}
                Err(e) => {
                    status.error = Some(e.clone());
                    return Err(e);
                }
            }
        }
        Ok(status.levels)
    }
}

pub struct Feed {
    encoder: Arc<Encoder>,
    rx: broadcast::Receiver<Arc<Output>>,
    seen: Option<Instant>,
    end: Option<u64>,
    skipped: u32,
}

impl Engine {
    pub fn subscribe(&self, source: &str, format: &Format, level: u8) -> Result<Feed> {
        self.attach(Some(source), format, level, None)
            .map(Feed::new)
    }

    fn attach(
        &self,
        input: Option<&str>,
        format: &Format,
        level: u8,
        current: Option<&Arc<Encoder>>,
    ) -> Result<Arc<Encoder>> {
        let mut registry = self.0.lock().unwrap();
        registry.retain(|weak| weak.strong_count() > 0);
        let mut source = None;
        for branch in registry.iter().filter_map(Weak::upgrade) {
            if branch.format.native != format.native {
                continue;
            }
            if branch.format == *format && branch.gain.get() == level {
                return Ok(branch);
            }
            source = Some(branch.source.clone());
        }
        // No other user of this branch can hear a slider change. The
        // registry lock serialises this check with new subscriptions.
        if let Some(encoder) = current {
            if encoder.format == *format && Arc::strong_count(encoder) == 1 {
                encoder.gain.set(level);
                return Ok(encoder.clone());
            }
        }
        let source = match source {
            Some(s) => s,
            None => Arc::new(Source::new(input.ok_or("Capture source changed")?)?),
        };
        let encoder = Arc::new(Encoder::new(source, format.clone(), level)?);
        registry.push(Arc::downgrade(&encoder));
        Ok(encoder)
    }
}

impl Feed {
    #[cfg(test)]
    pub(super) fn bitrate(&self) -> i32 {
        self.encoder
            .pipeline
            .pipeline
            .by_name("encoder")
            .unwrap()
            .property::<i32>("bitrate")
    }

    fn new(encoder: Arc<Encoder>) -> Self {
        Self {
            rx: encoder.packets.subscribe(),
            encoder,
            seen: None,
            end: None,
            skipped: 0,
        }
    }

    pub fn update(&mut self, engine: &Engine, format: &Format, level: u8) -> Result<()> {
        if self.encoder.gain.get() != level || self.encoder.format != *format {
            // Holding the previous branch keeps its capture alive through the switch.
            let next = engine.attach(None, format, level, Some(&self.encoder))?;
            // In-place slider changes preserve the receiver and its gap accounting.
            if !Arc::ptr_eq(&next, &self.encoder) {
                *self = Self::new(next);
            }
        }
        Ok(())
    }

    pub fn live_edge(&mut self) {
        self.rx = self.encoder.packets.subscribe();
        self.skipped = 0;
        self.end = None;
    }

    pub async fn next(&mut self) -> Result<(Arc<Output>, u32, u32)> {
        loop {
            match self.rx.recv().await {
                Ok(packet) => {
                    let missing = self
                        .end
                        .map_or(u64::from(self.skipped) * u64::from(packet.frames), |end| {
                            packet.before.saturating_sub(end)
                        });
                    self.end = Some(packet.before + u64::from(packet.frames));
                    return Ok((
                        packet,
                        std::mem::take(&mut self.skipped),
                        missing.min(u32::MAX as u64) as u32,
                    ));
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    self.skipped = self.skipped.saturating_add(n as u32);
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err("Audio capture ended".into())
                }
            }
        }
    }

    pub fn spectrum(&mut self, low_power: bool) -> Result<Option<[u8; 40]>> {
        if let Some((values, stamp)) = self.encoder.check(low_power)? {
            if self.seen != Some(stamp) {
                self.seen = Some(stamp);
                return Ok(Some(values));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TONE: &str = "audiotestsrc is-live=true samplesperbuffer=480 freq=440";

    fn format(mode: &str) -> Format {
        Format {
            native: false,
            video: false,
            eq: false,
            mode: mode.into(),
        }
    }

    async fn receive(feed: &mut Feed) -> (Arc<Output>, u32, u32) {
        tokio::time::timeout(Duration::from_secs(3), feed.next())
            .await
            .expect("timed out")
            .unwrap()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn share_buffers_split_on_mute_and_rejoin() {
        let engine = Engine::default();
        let pcm = format("pcm");
        let mut a = engine.subscribe(TONE, &pcm, 75).unwrap();
        let source = Arc::downgrade(&a.encoder.source);
        let mut b = engine.subscribe(TONE, &pcm, 75).unwrap();
        assert!(Arc::ptr_eq(&a.encoder, &b.encoder));
        let (left, _, _) = receive(&mut a).await;
        let (right, _, _) = receive(&mut b).await;
        assert!(Arc::ptr_eq(&left, &right));
        assert_eq!(left.frames, 480);
        assert!(left.bytes().iter().any(|&b| b != 0));
        b.update(&engine, &pcm, 0).unwrap();
        assert!(Arc::ptr_eq(&a.encoder.source, &b.encoder.source));
        assert!(!Arc::ptr_eq(&a.encoder, &b.encoder));
        assert!(receive(&mut b).await.0.bytes().iter().all(|&b| b == 0));
        assert!(receive(&mut a).await.0.bytes().iter().any(|&b| b != 0));
        b.update(&engine, &pcm, 75).unwrap();
        assert!(Arc::ptr_eq(&a.encoder, &b.encoder));
        drop(a);
        drop(b);
        assert!(source.upgrade().is_none());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn delayed_encoder_keeps_the_timestamp_of_its_own_input() {
        let engine = Engine::default();
        let mut feed = engine.subscribe(TONE, &format("rtc"), 100).unwrap();
        let input = feed.encoder.input.static_pad("src").unwrap();
        let started = Arc::new(std::sync::OnceLock::new());
        let probe = started.clone();
        input
            .add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                // Keep capturing, but don't let the backlog evict the delayed
                // packet from the four-packet WebRTC queue before we read it.
                if probe.set(Instant::now()).is_err() {
                    return gst::PadProbeReturn::Drop;
                }
                std::thread::sleep(Duration::from_millis(45));
                gst::PadProbeReturn::Ok
            })
            .unwrap();
        loop {
            let (packet, _, _) = receive(&mut feed).await;
            // Ignore any packets encoded before the probe was installed.
            if started.get().is_some_and(|&at| packet.ready >= at) {
                assert!(
                    packet.encoding >= Duration::from_millis(40),
                    "Delayed encoder packet was marked fresh"
                );
                assert!(packet.encoding > crate::rtc::MAX_QUEUE);
                return;
            }
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn independent_queues_and_live_rate_switch() {
        let engine = Engine::default();
        let high = format("rtc256");
        let mut a = engine.subscribe(TONE, &high, 100).unwrap();
        let mut b = engine.subscribe(TONE, &high, 100).unwrap();
        a.spectrum(true).unwrap();
        assert_eq!(
            a.encoder
                .pipeline
                .pipeline
                .by_name("encoder")
                .unwrap()
                .property::<i32>("complexity"),
            4
        );
        for _ in 0..12 {
            let (frame, skipped, _) = receive(&mut a).await;
            assert_eq!(skipped, 0);
            assert!(!frame.opus().is_empty());
        }
        let (_, skipped, missing) = receive(&mut b).await;
        assert!(skipped >= 7);
        assert_eq!(missing, skipped * 480);
        b.update(&engine, &format("rtc"), 100).unwrap();
        assert!(Arc::ptr_eq(&a.encoder.source, &b.encoder.source));
        assert_eq!(b.bitrate(), 128000);
        assert_eq!(a.bitrate(), 256000);
        assert!(!receive(&mut b).await.0.opus().is_empty());
        a.spectrum(false).unwrap();
        assert_eq!(
            a.encoder
                .pipeline
                .pipeline
                .by_name("encoder")
                .unwrap()
                .property::<i32>("complexity"),
            7
        );
    }
}
