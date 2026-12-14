use crate::Result;
use gst::prelude::*;
use gst_webrtc::{
    WebRTCICEGatheringState, WebRTCRTPTransceiver, WebRTCRTPTransceiverDirection, WebRTCSDPType,
    WebRTCSessionDescription,
};
use std::{
    sync::{atomic::Ordering, mpsc, Arc},
    time::Duration,
};

pub use crate::protocol::{adaptive, opus_bitrate, sample_frames};

impl crate::route::Route<'_> {
    pub fn capture(&self, native: bool, low_latency: bool) -> String {
        if native {
            format!(
                "pipewiresrc target-object={} stream-properties=props,stream.capture.sink=true",
                self.sink()
            )
        } else {
            // Request ~256 frames per read in Video sync and WebRTC. Only this capture stream
            // is affected, and the sound server chooses the actual period.
            let (latency, buffer) = if low_latency {
                (5334, 42672)
            } else {
                (10000, 120000)
            };
            format!("pulsesrc latency-time={latency} buffer-time={buffer} mute=false volume=1.0 device={}", self.monitor())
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

// Keep the GStreamer buffer mapped until the GTK thread assembles the
// WebSocket message. This avoids an allocation and copy per audio packet.
pub struct Packet {
    pub data: gst::MappedBuffer<gst::buffer::Readable>,
    pub age_ms: Option<u32>,
}

pub struct Pipeline {
    pipeline: gst::Pipeline,
    endpoint: gst::Element,
    bus: gst::Bus,
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        if let Err(e) = self.pipeline.set_state(gst::State::Null) {
            eprintln!("Failed to stop audio capture: {e}");
        }
    }
}

// A missing promise reply must not hold the audio route indefinitely.
fn negotiate(
    peer: &gst::Element,
    action: &str,
    description: Option<&WebRTCSessionDescription>,
) -> Result<Option<gst::Structure>> {
    let (tx, rx) = mpsc::channel();
    let promise = gst::Promise::with_change_func(move |reply| {
        let _ = tx.send(reply.map(|s| s.map(ToOwned::to_owned)));
    });
    if let Some(desc) = description {
        peer.emit_by_name::<()>(action, &[desc, &promise]);
    } else {
        peer.emit_by_name::<()>(action, &[&None::<gst::Structure>, &promise]);
    }
    let reply = rx
        .recv_timeout(Duration::from_secs(2))
        .map_err(|_| {
            promise.interrupt();
            format!("WebRTC {action} timed out")
        })?
        .map_err(|e| format!("WebRTC {action}: {e:?}"))?;
    if let Some(error) = reply
        .as_ref()
        .and_then(|s| s.get::<glib::Error>("error").ok())
    {
        return Err(format!("WebRTC {action}: {error}"));
    }
    Ok(reply)
}

fn local_description(peer: &gst::Element, kind: &str) -> Result<()> {
    let reply = negotiate(peer, &format!("create-{kind}"), None)?;
    let desc = reply
        .and_then(|s| s.get::<WebRTCSessionDescription>(kind).ok())
        .ok_or_else(|| format!("WebRTC {kind} failed"))?;
    negotiate(peer, "set-local-description", Some(&desc))?;
    Ok(())
}

fn gathered(peer: &gst::Element) -> Option<String> {
    if peer.property::<WebRTCICEGatheringState>("ice-gathering-state")
        != WebRTCICEGatheringState::Complete
    {
        return None;
    }
    peer.property::<Option<WebRTCSessionDescription>>("local-description")?
        .sdp()
        .as_text()
        .ok()
}

fn remote_description(peer: &gst::Element, kind: WebRTCSDPType, text: &str) -> Result<()> {
    let sdp = gst_sdp::SDPMessage::parse_buffer(text.as_bytes())
        .map_err(|e| format!("WebRTC SDP: {e}"))?;
    let desc = WebRTCSessionDescription::new(kind, sdp);
    negotiate(peer, "set-remote-description", Some(&desc))?;
    Ok(())
}

impl Pipeline {
    #[cfg(test)]
    pub fn new(source: &str, mode: &str, video: bool) -> Result<Self> {
        // Concurrent tests each get their own loopback port.
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let std::net::SocketAddr::V4(local) = socket.local_addr().unwrap() else {
            unreachable!()
        };
        drop(socket);
        Self::on_lan(source, mode, video, local)
    }

    pub fn on_lan(
        source: &str,
        mode: &str,
        video: bool,
        local: std::net::SocketAddrV4,
    ) -> Result<Self> {
        gst::init().map_err(|e| e.to_string())?;
        let bitrate = opus_bitrate(mode);
        let end = if let Some(rate) = bitrate {
            format!("opusenc name=encoder audio-type=restricted-lowdelay frame-size=10 bitrate={rate} complexity=7 \
                ! rtpopuspay pt=96 ! application/x-rtp,media=audio,encoding-name=OPUS,payload=96,clock-rate=48000,encoding-params=(string)2,sprop-stereo=(string)1 \
                ! webrtcbin name=out bundle-policy=max-bundle")
        } else {
            let encoder = match mode {
                "music" => "opusenc audio-type=restricted-lowdelay frame-size=10 bitrate=192000 bitrate-type=cbr complexity=7 ! ",
                "ima" if video => "adpcmenc blockalign=512 ! ",
                "ima" => "adpcmenc blockalign=1024 ! ",
                "flac" => "flacenc blocksize=1024 ! ",
                "pcm" | "pcm24" => "",
                _ => return Err("Invalid mode".into()),
            };
            format!("{encoder}appsink name=out sync=false max-buffers=32 drop=false")
        };
        // Keep capture and any resampling in float before packing 24-bit PCM.
        let convert = if mode == "pcm24" {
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
        let desc = format!("{source} ! {convert},layout=interleaved,rate=48000,channels=2{layout} ! spectrum bands=513 interval=50000000 threshold=-80 ! {end}");
        let pipeline = gst::parse_launch(&desc)
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "Expected audio pipeline")?;
        let endpoint = pipeline.by_name("out").ok_or("No audio endpoint")?;
        let bus = pipeline.bus().ok_or("No audio bus")?;
        if bitrate.is_some() {
            // A single bundled audio stream needs just one UDP socket. Keep
            // ICE off VPNs, public interfaces and arbitrary listening ports.
            // The older, no-default-features bindings don't expose the
            // WebRTCICE type. Check capabilities before setting properties.
            endpoint
                .find_property("ice-agent")
                .ok_or("WebRTC ICE unavailable. Use Adaptive.")?;
            let ice = endpoint
                .property::<Option<glib::Object>>("ice-agent")
                .ok_or("WebRTC ICE unavailable")?;
            glib::subclass::SignalId::lookup("add-local-ip-address", ice.type_())
                .ok_or("Cannot limit WebRTC to the local network. Use Adaptive.")?;
            for name in ["min-rtp-port", "max-rtp-port", "ice-tcp"] {
                if ice.find_property(name).is_none() {
                    return Err(
                        "This WebRTC backend cannot limit listening ports. Use Adaptive.".into(),
                    );
                }
            }
            ice.set_property("ice-tcp", false);
            ice.set_property("min-rtp-port", u32::from(local.port()));
            ice.set_property("max-rtp-port", u32::from(local.port()));
            if !ice.emit_by_name::<bool>("add-local-ip-address", &[&local.ip().to_string()]) {
                return Err("Cannot use the selected LAN address for WebRTC".into());
            }
            let transceiver = endpoint
                .emit_by_name::<Option<WebRTCRTPTransceiver>>("get-transceiver", &[&0i32])
                .ok_or("WebRTC transceiver unavailable")?;
            transceiver.set_direction(WebRTCRTPTransceiverDirection::Sendonly);
            // Allow the caps and ICE handshake through immediately, but don't
            // queue stale audio while the connection is being established.
            let peer = endpoint.downgrade();
            let pad = endpoint.static_pad("sink_0").ok_or("No WebRTC source")?;
            pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                use gst_webrtc::WebRTCPeerConnectionState;
                if peer.upgrade().is_some_and(|p| {
                    p.property::<WebRTCPeerConnectionState>("connection-state")
                        == WebRTCPeerConnectionState::Connected
                }) {
                    gst::PadProbeReturn::Remove
                } else {
                    gst::PadProbeReturn::Drop
                }
            });
        }
        let obj = Self {
            pipeline,
            endpoint,
            bus,
        };
        if obj.pipeline.set_state(gst::State::Playing).is_err() {
            obj.check()?;
            return Err("Unable to start capture".into());
        }
        Ok(obj)
    }

    pub fn monitor_rtp(&self, monitor: Arc<crate::network::RtpMonitor>, priority: bool) {
        // Called after the answer, when the media transport exists.
        let high = priority && self.request_audio_priority().is_some();
        monitor.high_priority.store(high, Ordering::Relaxed);
        if let Some(pad) = self.endpoint.static_pad("sink_0") {
            pad.add_probe(gst::PadProbeType::BUFFER, move |_, _| {
                monitor.packet();
                gst::PadProbeReturn::Ok
            });
        }
    }

    // The sender priority property alone can leave TOS at zero if the
    // original caps arrived before negotiation assigned the media ID.
    #[cfg(feature = "ice-priority")]
    fn request_audio_priority(&self) -> Option<()> {
        use gst_webrtc::{traits::WebRTCICEExt, WebRTCICE, WebRTCICEStream, WebRTCPriorityType};
        let sender = self
            .endpoint
            .emit_by_name::<Option<WebRTCRTPTransceiver>>("get-transceiver", &[&0i32])?
            .sender()?;
        sender.set_priority(WebRTCPriorityType::High);
        let transport = sender.transport()?.transport()?;
        transport.find_property("stream")?;
        let stream = transport
            .property_value("stream")
            .get::<WebRTCICEStream>()
            .ok()?;
        let ice = self.endpoint.property::<Option<WebRTCICE>>("ice-agent")?;
        // Expedited Forwarding for interactive audio, only on this ICE stream.
        ice.set_tos(&stream, 46 << 2);
        Some(())
    }

    #[cfg(not(feature = "ice-priority"))]
    fn request_audio_priority(&self) -> Option<()> {
        None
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
        let mut levels = [0u8; 40];
        let mut lo = 1;
        for (i, level) in levels.iter_mut().enumerate() {
            let hi = ((400f32.powf((i + 1) as f32 / 40.0)).round() as usize).max(lo + 1);
            let peak = values[lo..hi]
                .iter()
                .filter_map(|v| v.get::<f32>().ok())
                .fold(-80f32, f32::max);
            *level = (((peak + 76.) / 68.).clamp(0., 1.) * 100.).round() as u8;
            lo = hi;
        }
        Ok(Some(levels))
    }

    pub fn packet(&self) -> Result<Option<Packet>> {
        let sink = self
            .endpoint
            .downcast_ref::<gst_app::AppSink>()
            .ok_or("Expected an audio sink")?;
        let Some(sample) = sink.try_pull_sample(gst::ClockTime::from_mseconds(100)) else {
            self.check()?;
            return Ok(None);
        };
        let buffer = sample.buffer_owned().ok_or("Empty audio sample")?;
        if buffer.flags().contains(gst::BufferFlags::HEADER) {
            // flacenc emits the file marker, STREAMINFO and tags before audio.
            return Ok(None);
        }
        // PTS is the first sample. Convert it to the pipeline's running
        // clock before measuring its age, even if the segment starts late.
        let age_ms = buffer.pts().and_then(|pts| {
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

    pub fn begin_offer(&self) -> Result<bool> {
        let pad = self
            .endpoint
            .static_pad("sink_0")
            .ok_or("No WebRTC source")?;
        if pad.current_caps().is_none() {
            return Ok(false);
        }
        local_description(&self.endpoint, "offer")?;
        Ok(true)
    }
    pub fn offer(&self) -> Option<String> {
        gathered(&self.endpoint)
    }
    pub fn answer(&self, text: &str) -> Result<()> {
        remote_description(&self.endpoint, WebRTCSDPType::Answer, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Instant};

    fn wait_for<T>(mut poll: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = poll() {
                return value;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "WebRTC negotiation stalled"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn speaker_eq_response() {
        let rms = |freq, eq| {
            let tone = format!("audiotestsrc freq={freq} volume=0.8 samplesperbuffer=480");
            let source = if eq { speaker_eq(&tone) } else { tone };
            let pipeline = Pipeline::new(&source, "pcm", true).unwrap();
            let mut energy = 0.;
            for i in 0..30 {
                let packet = pipeline.packet().unwrap().unwrap();
                if i >= 10 {
                    for sample in packet.data.as_chunks::<2>().0 {
                        let v = f64::from(i16::from_le_bytes(*sample));
                        assert!(v.abs() < 32767.);
                        energy += v * v;
                    }
                }
            }
            f64::sqrt(energy / (20. * 480. * 2.))
        };
        let reference = rms(950, false);
        let bass = rms(60, true);
        let middle = rms(950, true);
        let presence = rms(3700, true);
        assert!(bass < 0.6 * middle && middle * 1.10 < presence && presence < reference);
        println!("EQ RMS: bass {bass:.0}, mids {middle:.0}, presence {presence:.0}, bypass {reference:.0}");
    }

    #[test]
    fn opus_round_trip() {
        for (mode, bitrate) in [("rtc", 128000), ("rtc256", 256000), ("rtc320", 320000)] {
            check_opus(mode, bitrate);
        }
    }

    fn check_opus(mode: &str, bitrate: i32) {
        // Use a left-only tone so duplicated mono cannot pass as stereo.
        let sender = Pipeline::new(
            "audiotestsrc is-live=true freq=440 samplesperbuffer=480 ! audio/x-raw,channels=1 ! audiopanorama panorama=-1",
            mode, false,
        ).unwrap();
        let monitor = Arc::new(crate::network::RtpMonitor::default());
        let priority = mode != "rtc";
        monitor.sharing(true);
        assert_eq!(
            sender
                .pipeline
                .by_name("encoder")
                .unwrap()
                .property::<i32>("bitrate"),
            bitrate
        );
        let pipeline = gst::parse_launch(concat!(
            "webrtcbin name=peer bundle-policy=max-bundle peer. ! queue ! rtpopusdepay ! opusdec ! ",
            "audioconvert ! audio/x-raw,format=S16LE,rate=48000 ! appsink name=decoded sync=false max-buffers=8 drop=true"
        )).unwrap().downcast::<gst::Pipeline>().unwrap();
        let peer = pipeline.by_name("peer").unwrap();
        // Both ends of this test stay on loopback, including offline hosts.
        let receiver_ice = peer.property::<glib::Object>("ice-agent");
        assert!(receiver_ice.emit_by_name::<bool>("add-local-ip-address", &[&"127.0.0.1"]));
        let receiver = Pipeline {
            bus: pipeline.bus().unwrap(),
            endpoint: pipeline.by_name("decoded").unwrap(),
            pipeline,
        };
        receiver.pipeline.set_state(gst::State::Playing).unwrap();
        wait_for(|| sender.begin_offer().unwrap().then_some(()));
        let offer = wait_for(|| sender.offer());
        let ice = sender.endpoint.property::<glib::Object>("ice-agent");
        let port = ice.property::<u32>("min-rtp-port");
        let candidates: Vec<_> = offer
            .lines()
            .filter(|line| line.starts_with("a=candidate:"))
            .collect();
        assert!(!candidates.is_empty());
        for candidate in candidates {
            let fields: Vec<_> = candidate.split_whitespace().collect();
            assert_eq!(fields[2].to_lowercase(), "udp");
            assert_eq!(fields[4], "127.0.0.1");
            assert_eq!(fields[5], port.to_string());
        }
        assert!(offer.to_ascii_lowercase().contains("opus/48000/2"));
        assert!(offer.contains("sprop-stereo=1"));
        remote_description(&peer, WebRTCSDPType::Offer, &offer).unwrap();
        local_description(&peer, "answer").unwrap();
        sender.answer(&wait_for(|| gathered(&peer))).unwrap();
        sender.monitor_rtp(monitor.clone(), priority);
        let mut energy = [0u64; 2];
        for _ in 0..10 {
            let pcm = wait_for(|| {
                sender.check().unwrap();
                receiver.packet().unwrap()
            });
            // 480 stereo sample frames per packet at 48 kHz is 10 ms.
            assert_eq!(pcm.data.len(), 480 * 2 * 2);
            for (i, bytes) in pcm.data.as_chunks::<2>().0.iter().enumerate() {
                energy[i % 2] += u64::from(i16::from_le_bytes(*bytes).unsigned_abs()).pow(2);
            }
        }
        let timing = monitor.take_report().unwrap();
        assert!(timing.packets >= 10);
        assert_eq!(
            timing.high_priority,
            priority && cfg!(feature = "ice-priority")
        );
        assert!(
            energy[0] > 100 * energy[1],
            "{mode} channel energy {energy:?}"
        );
    }
}
