// The audio thread is independent of the GUI and the websocket. The native
// callback only queues samples and never waits on a slow phone.
use crate::{mixer::Level, protocol, Result};
use flacenc::{
    bitsink::ByteSink,
    component::{BitRepr, StreamInfo},
    config::Encoder,
    error::{Verified, Verify},
    source::{Fill, FrameBuf},
};
use opus_rs::{Application, OpusEncoder};
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, LazyLock,
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

pub struct Packet {
    pub data: Vec<u8>,
    pub bitrate: u32,
    pub frames: u32,
    pub skipped_packets: u32,
    pub skipped_frames: u32,
    pub captured: Instant,
    pub ready: Instant,
    pub interval: Duration,
    pub spectrum: Option<[u8; 40]>,
}

fn pcm16(value: f32) -> i16 {
    (value * 32768.).round() as i16
}

struct Flac {
    buffer: FrameBuf,
    samples: Vec<i32>,
    info: StreamInfo,
    config: Verified<Encoder>,
}

impl Flac {
    fn new(frames: usize) -> Result<Self> {
        Ok(Self {
            buffer: FrameBuf::with_size(2, frames).map_err(|e| e.to_string())?,
            samples: Vec::with_capacity(2 * frames),
            info: StreamInfo::new(48_000, 2, 16).map_err(|e| e.to_string())?,
            config: Encoder::default()
                .into_verified()
                .map_err(|_| "Invalid FLAC configuration")?,
        })
    }

    fn encode(&mut self, input: &[f32], number: usize) -> Result<Vec<u8>> {
        self.samples.clear();
        self.samples
            .extend(input.iter().map(|&x| i32::from(pcm16(x))));
        self.buffer
            .fill_interleaved(&self.samples)
            .map_err(|e| e.to_string())?;
        let frame =
            flacenc::encode_fixed_size_frame(&self.config, &self.buffer, number, &self.info)
                .map_err(|e| e.to_string())?;
        let mut bytes = ByteSink::with_capacity(frame.count_bits());
        frame.write(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes.into_inner())
    }
}

// Microsoft IMA WAV blocks carry the predictor and step index for each
// channel, then alternating groups of eight samples, low nibble first.
fn ima(input: &[f32], index: &mut [usize; 2]) -> Vec<u8> {
    const STEP: [i32; 89] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60,
        66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371,
        408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878,
        2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
        8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086,
        29794, 32767,
    ];
    let mut out = Vec::with_capacity(input.len() / 2 + 7);
    let mut predictor = [0; 2];
    for c in 0..2 {
        let sample = pcm16(input[c]);
        predictor[c] = sample as i32;
        out.extend(sample.to_le_bytes());
        out.extend([index[c] as u8, 0]);
    }
    for group in input[2..].as_chunks::<16>().0 {
        for c in 0..2 {
            let mut bits = 0u32;
            for i in 0..8 {
                let step = STEP[index[c]];
                let delta = pcm16(group[2 * i + c]) as i32 - predictor[c];
                let mut remaining = delta.abs();
                let mut magnitude = step >> 3;
                let mut code = 0;
                for shift in 0..3 {
                    let change = step >> shift;
                    if remaining >= change {
                        remaining -= change;
                        magnitude += change;
                        code |= 4 >> shift;
                    }
                }
                let adjust = [-1, -1, -1, -1, 2, 4, 6, 8][code];
                index[c] = (index[c] as i32 + adjust).clamp(0, 88) as usize;
                if delta < 0 {
                    code |= 8;
                    magnitude = -magnitude;
                }
                predictor[c] = (predictor[c] + magnitude).clamp(-32768, 32767);
                bits |= (code as u32) << (4 * i);
            }
            out.extend(bits.to_le_bytes());
        }
    }
    out
}

struct Codec {
    mode: String,
    frames: usize,
    number: usize,
    opus: Option<Box<OpusEncoder>>,
    flac: Option<Box<Flac>>,
    ima_index: [usize; 2],
}

impl Codec {
    fn new(mode: &str, video: bool) -> Result<Self> {
        let frames = match mode {
            "ima" if video => 505,
            "ima" => 1017,
            "flac" => 1024,
            _ => 480,
        };
        let bitrate = protocol::opus_bitrate(mode).or_else(|| (mode == "music").then_some(192000));
        let opus = if let Some(rate) = bitrate {
            let mut encoder =
                Box::new(OpusEncoder::new(48000, 2, Application::RestrictedLowDelay)?);
            encoder.bitrate_bps = rate as i32;
            encoder.complexity = 7;
            encoder.use_cbr = mode == "music";
            Some(encoder)
        } else {
            None
        };
        Ok(Self {
            mode: mode.to_owned(),
            frames,
            opus,
            flac: (mode == "flac")
                .then(|| Flac::new(frames).map(Box::new))
                .transpose()?,
            number: 0,
            ima_index: [0; 2],
        })
    }

    fn encode(&mut self, samples: &[f32]) -> Result<Vec<u8>> {
        let data = match self.mode.as_str() {
            "pcm" => samples
                .iter()
                .flat_map(|&s| pcm16(s).to_le_bytes())
                .collect(),
            "pcm24" => {
                let mut out = Vec::with_capacity(samples.len() * 3);
                for sample in samples {
                    let value = (sample * 8388608.).round().clamp(-8388608., 8388607.) as i32;
                    out.extend_from_slice(&value.to_le_bytes()[..3]);
                }
                out
            }
            "ima" => ima(samples, &mut self.ima_index),
            "flac" => self.flac.as_mut().unwrap().encode(samples, self.number)?,
            _ => {
                let mut out = vec![0; if self.mode == "music" { 240 } else { 1275 }];
                let size = self.opus.as_mut().ok_or("Unknown codec")?.encode(
                    samples,
                    self.frames,
                    &mut out,
                )?;
                out.truncate(size);
                out
            }
        };
        if protocol::adaptive(&self.mode) {
            protocol::sample_frames(&self.mode, &data)?;
        }
        self.number = (self.number + 1) % (1 << 31);
        Ok(data)
    }
}

// Peaking biquads, with the same band centres and gains as the GTK preset.
struct Band {
    coeff: [f32; 5],
    delay: [[f32; 2]; 2],
}
impl Band {
    fn new(hz: f32, gain: f32) -> Self {
        let a = 10f32.powf(gain / 40.);
        let w = std::f32::consts::TAU * hz / 48000.;
        let alpha = w.sin() / (2. * 1.4);
        let b = -2. * w.cos();
        Self {
            coeff: [1. + alpha * a, b, 1. - alpha * a, b, 1. - alpha / a]
                .map(|x| x / (1. + alpha / a)),
            delay: [[0.; 2]; 2],
        }
    }
    fn apply(&mut self, channel: usize, sample: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.coeff;
        let d = &mut self.delay[channel];
        let out = sample * b0 + d[0];
        d[0] = sample * b1 + d[1] - out * a1;
        d[1] = sample * b2 - out * a2;
        out
    }
}

// Goertzel filters. Keep both channels so anti-phase audio remains visible.
fn spectrum(input: &[f32]) -> [u8; 40] {
    static FACTORS: LazyLock<[f32; 40]> = LazyLock::new(|| {
        std::array::from_fn(|i| {
            let frequency = 50. * 320f32.powf(i as f32 / 39.);
            2. * (std::f32::consts::TAU * frequency / 48000.).cos()
        })
    });
    let factors = &*FACTORS;
    let mut power = [0f32; 40];
    for c in 0..2 {
        let mut prev = [0.; 40];
        let mut older = [0.; 40];
        for &x in input[c..].iter().step_by(2) {
            // Process independent bands together so the compiler can vectorize
            // the recurrence without changing sample order in any one band.
            for i in 0..40 {
                let next = x + factors[i] * prev[i] - older[i];
                older[i] = prev[i];
                prev[i] = next;
            }
        }
        for i in 0..40 {
            power[i] += prev[i] * prev[i] + older[i] * older[i] - factors[i] * prev[i] * older[i];
        }
    }
    let scale = (input.len() as f32 / 4.).powi(2);
    power.map(|value| {
        let db = 10. * (value / scale).max(1e-8).log10();
        ((db + 80.) * 90. / 80.).clamp(0., 90.) as u8
    })
}

pub struct Pipeline {
    codec: Codec,
    gain: Level,
    requested_rate: Option<Arc<AtomicU32>>,
    eq: Vec<Band>,
    samples: Vec<f32>,
    visual_clock: usize,
    last_capture: Option<Instant>,
    interval: Duration,
    skipped_packets: u32,
    skipped_frames: u32,
    tx: mpsc::Sender<Packet>,
    previous: Option<[f32; 2]>,
    phase: u64,
}

impl Pipeline {
    pub fn new(mode: &str, video: bool, eq: bool, tx: mpsc::Sender<Packet>) -> Result<Self> {
        let eq = if eq {
            [
                (29., -12.),
                (59., -8.),
                (119., -3.),
                (237., -1.5),
                (1889., 1.),
                (3770., 1.5),
            ]
            .map(|(f, g)| Band::new(f, g))
            .into()
        } else {
            Vec::new()
        };
        Ok(Self {
            codec: Codec::new(mode, video)?,
            gain: Level::default(),
            requested_rate: None,
            eq,
            tx,
            samples: Vec::with_capacity(2048),
            visual_clock: 0,
            last_capture: None,
            interval: Duration::ZERO,
            skipped_packets: 0,
            skipped_frames: 0,
            previous: None,
            phase: 0,
        })
    }

    pub fn with_volume(mut self, gain: Level) -> Self {
        self.gain = gain;
        self
    }

    pub fn with_rate(mut self, rate: Arc<AtomicU32>) -> Self {
        if self.codec.mode == "rtc256" {
            self.requested_rate = Some(rate);
        }
        self
    }

    pub fn missed(&mut self, blocks: u64) {
        // Input arrives in 480-frame blocks, individual codecs have different frame sizes.
        let frames = blocks
            .saturating_mul(480)
            .saturating_add(self.samples.len() as u64 / 2);
        self.skipped_frames = self
            .skipped_frames
            .saturating_add(frames.min(u32::MAX as u64) as u32);
        self.skipped_packets = self.skipped_packets.saturating_add(
            frames
                .div_ceil(self.codec.frames as u64)
                .min(u32::MAX as u64) as u32,
        );
        self.samples.clear();
        self.last_capture = None;
    }

    // Maintain fractional phase across callback boundaries, including 44.1 kHz.
    pub fn push(&mut self, input: &[f32], channels: usize, rate: u32, now: Instant) -> Result<()> {
        if let Some(previous) = self.last_capture.replace(now) {
            self.interval = self.interval.max(now.saturating_duration_since(previous));
        }
        // Both native recorders already supply interleaved 48 kHz stereo.
        if channels == 2 && rate == 48_000 {
            return self.stereo(input.as_chunks::<2>().0, now);
        }
        for frame in input.chunks_exact(channels) {
            let pair = [frame[0], frame[1.min(channels - 1)]];
            if rate == 48000 {
                self.stereo(&[pair], now)?;
                continue;
            }
            let Some(last) = self.previous.replace(pair) else {
                continue;
            };
            while self.phase < 48000 {
                let fraction = self.phase as f32 / 48000.;
                self.stereo(
                    &[std::array::from_fn(|i| {
                        last[i] + (pair[i] - last[i]) * fraction
                    })],
                    now,
                )?;
                self.phase += rate as u64;
            }
            self.phase -= 48000;
        }
        Ok(())
    }

    fn stereo(&mut self, mut input: &[[f32; 2]], now: Instant) -> Result<()> {
        while !input.is_empty() {
            let needed = self.codec.frames - self.samples.len() / 2;
            let (chunk, rest) = input.split_at(needed.min(input.len()));
            input = rest;
            let finite = |x: f32| if x.is_finite() { x } else { 0. };
            if self.eq.is_empty() {
                self.samples.extend(
                    chunk
                        .as_flattened()
                        .iter()
                        .map(|&x| finite(x).clamp(-1., 1.)),
                );
            } else {
                for pair in chunk {
                    for (c, &sample) in pair.iter().enumerate() {
                        let mut x = finite(sample) * 0.75;
                        for band in &mut self.eq {
                            x = band.apply(c, x);
                        }
                        self.samples.push(x.clamp(-1., 1.));
                    }
                }
            }
            if chunk.len() < needed {
                break;
            }
            self.visual_clock += self.codec.frames;
            let visual = self.visual_clock >= 2400;
            if visual {
                self.visual_clock -= 2400;
            }
            // A full queue already drops this block. Skip spectrum analysis,
            // encoding and allocation, but keep the EQ and resampler running.
            let permit = match self.tx.try_reserve() {
                Ok(permit) => permit,
                Err(mpsc::error::TrySendError::Full(_)) => {
                    self.skipped_packets = self.skipped_packets.saturating_add(1);
                    self.skipped_frames =
                        self.skipped_frames.saturating_add(self.codec.frames as u32);
                    self.samples.clear();
                    continue;
                }
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    return Err("Listener disconnected".into())
                }
            };
            // Capture already includes the PC level. Apply only the personal
            // level and preserve every bit of full-volume PCM.
            let percent = self.gain.get();
            if percent < 100 {
                let gain = f32::from(percent) / 100.;
                for sample in &mut self.samples {
                    *sample *= gain;
                }
            }
            let spectrum = visual.then(|| spectrum(&self.samples));
            let mut bitrate = 0;
            if let Some(rate) = &self.requested_rate {
                bitrate = rate.load(Ordering::Relaxed);
                self.codec.opus.as_mut().unwrap().bitrate_bps = bitrate as i32;
            }
            let data = self.codec.encode(&self.samples)?;
            self.samples.clear();
            permit.send(Packet {
                captured: now,
                ready: Instant::now(),
                interval: std::mem::take(&mut self.interval),
                bitrate,
                frames: self.codec.frames as u32,
                skipped_packets: std::mem::take(&mut self.skipped_packets),
                skipped_frames: std::mem::take(&mut self.skipped_frames),
                data,
                spectrum,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    #[test]
    fn bitrate_switches_at_frame_boundaries_and_keeps_the_same_encoder() {
        let (tx, mut rx) = mpsc::channel(1);
        let requested = Arc::new(AtomicU32::new(256000));
        let mut pipeline = Pipeline::new("rtc256", false, false, tx)
            .unwrap()
            .with_rate(requested.clone());
        let tone = std::array::from_fn::<_, 960, _>(|i| (i as f32 * 0.13).sin() * 0.5);
        for rate in [256000, 128000, 256000] {
            requested.store(rate, Ordering::Relaxed);
            pipeline.push(&tone, 2, 48000, Instant::now()).unwrap();
            let packet = rx.try_recv().unwrap();
            assert_eq!(
                pipeline.codec.opus.as_ref().unwrap().bitrate_bps,
                rate as i32
            );
            assert_eq!(packet.bitrate, rate);
            assert!(!packet.data.is_empty());
        }
        assert_eq!(pipeline.codec.number, 3);
    }

    #[test]
    fn recorder_lag_accounts_for_partial_codec_blocks() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut p = Pipeline::new("ima", false, false, tx).unwrap();
        p.push(&[0.5; 960], 2, 48000, Instant::now()).unwrap();
        p.missed(2);
        p.push(&[0.0; 2034], 2, 48000, Instant::now()).unwrap();
        let packet = rx.try_recv().unwrap();
        assert_eq!(packet.skipped_packets, 2);
        assert_eq!(packet.skipped_frames, 1440);
    }

    #[test]
    fn full_queue_skips_encoding_and_reports_dropped_blocks_on_recovery() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut pipeline = Pipeline::new("pcm", false, false, tx).unwrap();
        let now = Instant::now();
        pipeline.push(&[0.; 960 * 4], 2, 48000, now).unwrap();
        assert_eq!(pipeline.codec.number, 1);
        assert_eq!(rx.try_recv().unwrap().skipped_packets, 0);

        pipeline.push(&[0.25; 960], 2, 48000, now).unwrap();
        let resumed = rx.try_recv().unwrap();
        assert_eq!(resumed.skipped_packets, 3);
        assert_eq!(resumed.data, [0, 32].repeat(960));
        assert!(resumed.spectrum.is_some());
        pipeline.push(&[0.; 960], 2, 48000, now).unwrap();
        assert_eq!(rx.try_recv().unwrap().skipped_packets, 0);
        drop(rx);
        assert!(pipeline.push(&[0.; 960], 2, 48000, now).is_err());
        assert_eq!(pipeline.codec.number, 3);
    }

    #[test]
    fn spectrum_keeps_anti_phase_stereo_and_finds_the_tone() {
        assert_eq!(spectrum(&[0.; 960]), [0; 40]);
        let hz = 50. * 320f32.powf(24. / 39.);
        for frames in [480, 505, 1017, 1024] {
            let mut tone: Vec<_> = (0..frames)
                .flat_map(|i| {
                    let x = (std::f32::consts::TAU * hz * i as f32 / 48_000.).sin() * 0.5;
                    [x, -x]
                })
                .collect();
            let levels = spectrum(&tone);
            assert!(levels[24] >= 85);
            assert_eq!(levels.iter().max(), Some(&levels[24]));
            for [left, right] in tone.as_chunks_mut::<2>().0 {
                *right = *left;
            }
            assert_eq!(levels, spectrum(&tone));
        }
    }

    #[test]
    fn live_stream_volume_changes_both_channels_in_place() {
        for (mode, width, scale) in [("pcm", 2, 32_768), ("pcm24", 3, 8_388_608)] {
            let (tx, mut rx) = mpsc::channel(1);
            let gain = Level::default();
            let mut p = Pipeline::new(mode, false, false, tx)
                .unwrap()
                .with_volume(gain.clone());
            let stereo = [scale / 4 + 50, -scale / 2 - 56, scale - 1, -scale, 1, -1];
            let signal = stereo.map(|x| x as f32 / scale as f32).repeat(160);
            for personal in [0, 100, 50, 25, 0, 25, 37, 1, 100, 255] {
                gain.set(personal);
                p.push(&signal, 2, 48_000, Instant::now()).unwrap();
                let packet = rx.try_recv().unwrap();
                let expected = stereo
                    .iter()
                    .flat_map(|&x| {
                        let value =
                            (f64::from(x) * f64::from(personal.min(100)) / 100.).round() as i32;
                        value.to_le_bytes().into_iter().take(width)
                    })
                    .collect::<Vec<_>>()
                    .repeat(160);
                assert!(packet.data == expected, "{mode} at {personal}%");
            }
        }
    }

    #[test]
    fn native_stereo_matches_individual_frames_across_codec_boundaries() {
        let input: Vec<[f32; 2]> = (0..5120)
            .map(|i| match i % 101 {
                0 => [f32::NAN, f32::INFINITY],
                1 => [f32::NEG_INFINITY, -1.5],
                _ => [(i as f32 * 0.13).sin() * 1.2, (i as f32 * 0.07).cos()],
            })
            .collect();
        for mode in ["pcm", "pcm24", "ima", "flac", "music"] {
            for eq in [false, true] {
                let (tx, mut rx) = mpsc::channel(16);
                let (single_tx, mut single_rx) = mpsc::channel(16);
                let mut batch = Pipeline::new(mode, false, eq, tx).unwrap();
                let mut single = Pipeline::new(mode, false, eq, single_tx).unwrap();
                let now = Instant::now();
                for block in input.chunks(480) {
                    batch.push(block.as_flattened(), 2, 48_000, now).unwrap();
                    for pair in block {
                        single.push(pair, 2, 48_000, now).unwrap();
                    }
                }
                assert_eq!(rx.len(), input.len() / batch.codec.frames);
                assert_eq!(rx.len(), single_rx.len());
                while let Ok(packet) = rx.try_recv() {
                    let expected = single_rx.try_recv().unwrap();
                    assert!(packet.data == expected.data, "{mode}, EQ={eq}");
                    assert_eq!(packet.spectrum, expected.spectrum);
                }
                assert_eq!(batch.samples, single.samples);
            }
        }
    }

    #[test]
    fn resampling_keeps_phase_and_stereo() {
        for rate in [44100, 48000, 96000] {
            let (tx, mut rx) = mpsc::channel(105);
            let mut p = Pipeline::new("pcm", false, false, tx).unwrap();
            let input = [0.25, -0.5].repeat(rate + 1);
            for chunk in input.chunks(302) {
                p.push(chunk, 2, rate as u32, Instant::now()).unwrap();
            }
            assert_eq!(rx.len(), 100);
            while let Ok(packet) = rx.try_recv() {
                assert_eq!(packet.data, [0, 32, 0, 192].repeat(480));
            }
        }
    }

    #[test]
    fn phone_decodes_every_adaptive_format() {
        let mut command = Command::new("node");
        command
            .arg("../tests/portable-codecs.cjs")
            .stdin(Stdio::piped());
        let mut node = command
            .spawn()
            .expect("Install Node.js for the browser decoder tests");
        let mut stdin = node.stdin.take().unwrap();
        for (mode, video) in [
            ("pcm", false),
            ("pcm24", true),
            ("ima", true),
            ("ima", false),
            ("flac", false),
            ("music", true),
        ] {
            let mut codec = Codec::new(mode, video).unwrap();
            for block in 0..16 {
                let samples: Vec<f32> = (block * codec.frames..(block + 1) * codec.frames)
                    .flat_map(|i| {
                        [440., 1200.]
                            .map(|hz| (std::f32::consts::TAU * i as f32 * hz / 48000.).sin() * 0.5)
                    })
                    .collect();
                let bytes = codec.encode(&samples).unwrap();
                let expected: Vec<_> = samples.iter().copied().map(pcm16).collect();
                writeln!(
                    stdin,
                    "{}",
                    serde_json::json!([mode, block, expected, bytes])
                )
                .unwrap();
            }
        }
        drop(stdin);
        assert!(node.wait().unwrap().success());
    }
}
