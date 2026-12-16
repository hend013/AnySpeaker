use crate::{mixer::Level, protocol::opus_bitrate, Result};
use gst::prelude::*;
use std::sync::LazyLock;

pub mod engine;

impl crate::route::Route<'_> {
    pub fn capture(&self, native: bool) -> String {
        if native {
            format!(
                "pipewiresrc target-object={} stream-properties=props,stream.capture.sink=true",
                self.sink()
            )
        } else {
            // One low-latency monitor serves every preset. Request ~256
            // frames per read without changing the sound server's settings.
            format!(
                "pulsesrc latency-time=5334 buffer-time=42672 mute=false volume=1.0 device={}",
                self.monitor()
            )
        }
    }
}

// The filter lives on the PC before encoding so it works on both transports.
// Leave the pipeline completely untouched when the listener has EQ off.
pub fn speaker_eq(source: &str) -> String {
    format!(
        "{source} ! audioconvert ! audio/x-raw,format=F32LE ! volume volume=0.75 ! \
        equalizer-10bands band0=-12 band1=-8 band2=-3 band3=-1.5 band6=1 band7=1.5"
    )
}

#[cfg(test)]
pub struct Packet {
    pub data: gst::MappedBuffer<gst::buffer::Readable>,
    pub age_ms: Option<u32>,
}

// The temporary output stays at unity. Only the listener’s level is applied
// here. Even a full-scale 24-bit sample × 100 fits in i32.
fn scale_pcm(data: &mut [u8], pcm24: bool, percent: u8) {
    if percent == 0 {
        data.fill(0);
        return;
    }
    let scale = |sample: i32| {
        let product = sample * i32::from(percent);
        (product + product.signum() * 50) / 100
    };
    if pcm24 {
        for sample in data.as_chunks_mut::<3>().0 {
            let [low, mid, high] = *sample;
            // Put the sign bit in bit 31 before the arithmetic shift.
            let value = i32::from_le_bytes([0, low, mid, high]) >> 8;
            sample.copy_from_slice(&scale(value).to_le_bytes()[..3]);
        }
    } else {
        for sample in data.as_chunks_mut::<2>().0 {
            let value = i32::from(i16::from_le_bytes(*sample));
            *sample = (scale(value) as i16).to_le_bytes();
        }
    }
}

pub struct Pipeline {
    pipeline: gst::Pipeline,
    endpoint: gst_app::AppSink,
    bus: gst::Bus,
    #[cfg(test)]
    video: bool,
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        if let Err(e) = self.pipeline.set_state(gst::State::Null) {
            eprintln!("Failed to stop audio capture: {e}");
        }
    }
}

impl Pipeline {
    #[cfg(test)]
    pub fn new(source: &str, mode: &str, video: bool) -> Result<Self> {
        Self::with_volume(source, mode, video, Level::default())
    }

    #[cfg(test)]
    pub fn with_volume(source: &str, mode: &str, video: bool, gain: Level) -> Result<Self> {
        Self::create(source, mode, video, gain, false)
    }

    fn create(source: &str, mode: &str, video: bool, gain: Level, shared: bool) -> Result<Self> {
        gst::init().map_err(|e| e.to_string())?;
        let bitrate = opus_bitrate(mode);
        let end = if let Some(rate) = bitrate {
            format!("opusenc name=encoder audio-type=restricted-lowdelay frame-size=10 bitrate={rate} complexity=7 \
                ! appsink name=out sync=false max-buffers=1 drop=true")
        } else {
            let encoder = match mode {
                "music" => include_str!("media/music.gst").trim(),
                "ima" if video => "adpcmenc blockalign=512",
                "ima" => "adpcmenc blockalign=1024",
                "flac" => "flacenc blocksize=1024",
                "pcm" | "pcm24" => "",
                _ => return Err("Invalid mode".into()),
            };
            let encoder = encoder.replacen("opusenc ", "opusenc name=encoder ", 1);
            let separator = if encoder.is_empty() { "" } else { " ! " };
            format!("{encoder}{separator}appsink name=out sync=false max-buffers=32 drop=false")
        };
        // Keep capture and any resampling in float before packing 24-bit PCM.
        let pcm24 = mode == "pcm24";
        let convert = if shared && pcm24 {
            "audioconvert ! audio/x-raw,format=S24LE"
        } else if shared {
            "audioconvert ! audio/x-raw,format=S16LE"
        } else if pcm24 {
            "audio/x-raw,format=F32LE ! audioresample ! audioconvert ! audio/x-raw,format=S24LE"
        } else {
            "audioconvert ! audioresample ! audio/x-raw,format=S16LE"
        };
        // With an unpositioned stereo input opusenc can emit two independent
        // mono streams. The phone decoder expects a single stereo stream.
        let layout = if mode == "music" || bitrate.is_some() {
            ",channel-mask=(bitmask)0x3"
        } else {
            ""
        };
        // Apply stream volume after sample conversion (including dithering)
        // and before the spectrum and encoder. Unity is a transparent bypass.
        let desc = format!("{source} ! {convert},layout=interleaved,rate=48000,channels=2{layout} ! spectrum name=analyser bands=513 interval=50000000 threshold=-80 ! {end}");
        let pipeline = gst::parse::launch(&desc)
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "Expected audio pipeline")?;
        let endpoint = pipeline
            .by_name("out")
            .and_then(|element| element.downcast::<gst_app::AppSink>().ok())
            .ok_or("Expected an audio sink")?;
        endpoint.set_enable_last_sample(false);
        let bus = pipeline.bus().ok_or("No audio bus")?;
        // Apply changes at buffer boundaries, including the first buffer of
        // a rebuilt WebRTC peer. No control message can delay negotiation.
        let input = pipeline
            .by_name("analyser")
            .and_then(|element| element.static_pad("sink"))
            .ok_or("No stream volume control")?;
        input
            .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                let percent = gain.get();
                if percent == 100 {
                    return gst::PadProbeReturn::Ok;
                }
                let Some(buffer) = info.buffer_mut() else {
                    return gst::PadProbeReturn::Drop;
                };
                let Ok(mut data) = buffer.make_mut().map_writable() else {
                    // Never forward an unattenuated buffer when the user muted it.
                    return gst::PadProbeReturn::Drop;
                };
                scale_pcm(data.as_mut_slice(), pcm24, percent);
                gst::PadProbeReturn::Ok
            })
            .ok_or("Could not attach stream volume control")?;
        let obj = Self {
            pipeline,
            endpoint,
            bus,
            #[cfg(test)]
            video,
        };
        if obj.pipeline.set_state(gst::State::Playing).is_err() {
            obj.check()?;
            return Err("Unable to start capture".into());
        }
        Ok(obj)
    }

    pub fn check(&self) -> Result<Option<[u8; 40]>> {
        // After a stall, analyse only the newest spectrum.
        let mut latest = None;
        while let Some(msg) = self.bus.pop() {
            match msg.view() {
                gst::MessageView::Error(e) => return Err(e.error().to_string()),
                gst::MessageView::Eos(_) => return Err("Audio capture ended".into()),
                gst::MessageView::Element(e)
                    if e.structure().is_some_and(|s| s.name() == "spectrum") =>
                {
                    latest = Some(msg)
                }
                _ => {}
            }
        }
        let Some(s) = latest.as_ref().and_then(|msg| msg.structure()) else {
            return Ok(None);
        };
        let values = s
            .get::<gst::ListRef>("magnitude")
            .map_err(|e| e.to_string())?;
        if values.len() != 513 {
            return Ok(None);
        }
        // The FFT size and sample rate are fixed across listeners.
        static BANDS: LazyLock<[std::ops::Range<usize>; 40]> = LazyLock::new(|| {
            let mut lo = 1;
            std::array::from_fn(|i| {
                let hi = ((400f32.powf((i + 1) as f32 / 40.0)).round() as usize).max(lo + 1);
                let range = lo..hi;
                lo = hi;
                range
            })
        });
        let mut levels = [0u8; 40];
        for (level, band) in levels.iter_mut().zip(BANDS.iter()) {
            let peak = values[band.clone()]
                .iter()
                .filter_map(|v| v.get::<f32>().ok())
                .fold(-80f32, f32::max);
            *level = (((peak + 76.) / 68.).clamp(0., 1.) * 100.).round() as u8;
        }
        Ok(Some(levels))
    }

    #[cfg(test)]
    pub fn packet(&self) -> Result<Option<Packet>> {
        let Some(sample) = self
            .endpoint
            .try_pull_sample(gst::ClockTime::from_mseconds(100))
        else {
            self.check()?;
            return Ok(None);
        };
        let buffer = sample.buffer_owned().ok_or("Empty audio sample")?;
        if buffer.flags().contains(gst::BufferFlags::HEADER) {
            // flacenc emits the file marker, STREAMINFO and tags before audio.
            return Ok(None);
        }
        // Only Video sync sends the first sample's age. Convert its PTS
        // to running time even if the segment starts late.
        let age_ms = buffer.pts().filter(|_| self.video).and_then(|pts| {
            let segment = sample.segment()?.downcast_ref::<gst::ClockTime>()?;
            let start = segment.to_running_time(pts)?;
            let now = self.pipeline.current_running_time()?;
            u32::try_from(now.checked_sub(start)?.mseconds()).ok()
        });
        let data = buffer
            .into_mapped_buffer_readable()
            .map_err(|_| "Could not map audio")?;
        Ok(Some(Packet { data, age_ms }))
    }
}

#[cfg(test)]
mod tests;
