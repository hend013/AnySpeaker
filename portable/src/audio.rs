// The audio thread is independent of the GUI and the websocket. The native
// callback only queues samples and never waits on a slow phone.
use crate::{protocol, Result};
use flacenc::{
    bitsink::ByteSink,
    component::{BitRepr, StreamInfo},
    config::Encoder,
    error::Verify,
    source::{Fill, FrameBuf},
};
use opus_rs::{Application, OpusEncoder};
use std::time::Instant;
use tokio::sync::mpsc;

pub struct Packet {
    pub data: Vec<u8>,
    pub frames: u32,
    pub captured: Instant,
    pub spectrum: Option<[u8; 40]>,
}

fn pcm16(value: f32) -> i16 {
    (value * 32768.).round() as i16
}

fn flac(input: &[f32], number: usize) -> Result<Vec<u8>> {
    let mut buffer = FrameBuf::with_size(2, 1024).map_err(|e| e.to_string())?;
    let samples: Vec<_> = input.iter().map(|&x| i32::from(pcm16(x))).collect();
    buffer
        .fill_interleaved(&samples)
        .map_err(|e| e.to_string())?;
    let info = StreamInfo::new(48_000, 2, 16).map_err(|e| e.to_string())?;
    let config = Encoder::default()
        .into_verified()
        .map_err(|_| "Invalid FLAC configuration")?;
    let frame = flacenc::encode_fixed_size_frame(&config, &buffer, number, &info)
        .map_err(|e| e.to_string())?;
    let mut bytes = ByteSink::new();
    frame.write(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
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
            "flac" => flac(samples, self.number)?,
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
    std::array::from_fn(|i| {
        let frequency = 50. * 320f32.powf(i as f32 / 39.);
        let factor = 2. * (std::f32::consts::TAU * frequency / 48000.).cos();
        let mut power = 0f32;
        for c in 0..2 {
            let (mut prev, mut older) = (0., 0.);
            for &x in input[c..].iter().step_by(2) {
                (prev, older) = (x + factor * prev - older, prev);
            }
            power += prev * prev + older * older - factor * prev * older;
        }
        let db = 10.
            * (power / (input.len() as f32 / 4.).powi(2))
                .max(1e-8)
                .log10();
        ((db + 80.) * 90. / 80.).clamp(0., 90.) as u8
    })
}

pub struct Pipeline {
    codec: Codec,
    eq: Vec<Band>,
    samples: Vec<f32>,
    visual_clock: usize,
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
            eq,
            tx,
            samples: Vec::with_capacity(2048),
            visual_clock: 0,
            previous: None,
            phase: 0,
        })
    }

    // Maintain fractional phase across callback boundaries, including 44.1 kHz.
    pub fn push(&mut self, input: &[f32], channels: usize, rate: u32, now: Instant) -> Result<()> {
        for frame in input.chunks_exact(channels) {
            let pair = [frame[0], frame[1.min(channels - 1)]];
            if rate == 48000 {
                self.stereo(pair, now)?;
                continue;
            }
            let Some(last) = self.previous.replace(pair) else {
                continue;
            };
            while self.phase < 48000 {
                let fraction = self.phase as f32 / 48000.;
                self.stereo(
                    std::array::from_fn(|i| last[i] + (pair[i] - last[i]) * fraction),
                    now,
                )?;
                self.phase += rate as u64;
            }
            self.phase -= 48000;
        }
        Ok(())
    }

    fn stereo(&mut self, pair: [f32; 2], now: Instant) -> Result<()> {
        for (c, mut x) in pair.into_iter().enumerate() {
            if !x.is_finite() {
                x = 0.;
            }
            if !self.eq.is_empty() {
                x *= 0.75;
                for band in &mut self.eq {
                    x = band.apply(c, x);
                }
            }
            self.samples.push(x.clamp(-1., 1.));
        }
        if self.samples.len() == self.codec.frames * 2 {
            self.visual_clock += self.codec.frames;
            let spectrum = (self.visual_clock >= 2400).then(|| {
                self.visual_clock -= 2400;
                spectrum(&self.samples)
            });
            let data = self.codec.encode(&self.samples)?;
            self.samples.clear();
            let packet = Packet {
                captured: now,
                frames: self.codec.frames as u32,
                data,
                spectrum,
            };
            match self.tx.try_send(packet) {
                Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => {}
                Err(mpsc::error::TrySendError::Closed(_)) => {
                    return Err("Listener disconnected".into())
                }
            }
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
