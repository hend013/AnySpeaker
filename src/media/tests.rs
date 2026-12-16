use super::*;
use crate::protocol;
use gst_webrtc::{WebRTCICEGatheringState, WebRTCSDPType, WebRTCSessionDescription};
use std::{
    sync::{atomic::Ordering, mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

// Use an independent GStreamer receiver to verify the Rust WebRTC sender.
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
fn live_stream_volume_preserves_pcm_precision_and_mutes_immediately() {
    // Feed one buffer at a time so pre-buffered samples can't mask a
    // delayed volume change. Preserve low bits in both stereo channels.
    for (mode, format, width) in [("pcm", "S16LE", 2), ("pcm24", "F32LE", 3)] {
        let gain = Level::default();
        let source = format!("appsrc name=input is-live=true format=time caps=audio/x-raw,format={format},layout=interleaved,rate=48000,channels=2");
        let pipeline = Pipeline::with_volume(&source, mode, false, gain.clone()).unwrap();
        let input = pipeline
            .pipeline
            .by_name("input")
            .unwrap()
            .downcast::<gst_app::AppSrc>()
            .unwrap();
        let stereo = if width == 2 {
            [0x2032i32, -0x4038, 0x7fff, -0x8000, 1, -1]
        } else {
            [0x200032, -0x400038, 0x7fffff, -0x800000, 1, -1]
        };
        let signal = stereo
            .iter()
            .flat_map(|&x| {
                if width == 2 {
                    (x as i16).to_le_bytes().to_vec()
                } else {
                    (x as f32 / 8_388_608.).to_le_bytes().to_vec()
                }
            })
            .collect::<Vec<_>>()
            .repeat(160);
        for personal in [0, 100, 50, 25, 0, 25, 37, 1, 100, 255] {
            gain.set(personal);
            input
                .push_buffer(gst::Buffer::from_mut_slice(signal.clone()))
                .unwrap();
            let packet = pipeline.packet().unwrap().unwrap();
            let expected = stereo
                .iter()
                .flat_map(|&x| {
                    let level = (f64::from(x) * f64::from(personal.min(100)) / 100.).round() as i32;
                    level.to_le_bytes().into_iter().take(width)
                })
                .collect::<Vec<_>>()
                .repeat(160);
            assert_eq!(packet.data.len(), expected.len());
            assert!(
                packet.data.as_slice() == expected,
                "{mode} at {personal}%: {:?} vs {:?}",
                &packet.data[..stereo.len() * width],
                &expected[..stereo.len() * width]
            );
        }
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
    println!(
        "EQ RMS: bass {bass:.0}, mids {middle:.0}, presence {presence:.0}, bypass {reference:.0}"
    );
}

#[test]
fn opus_round_trip() {
    for (mode, bitrate) in [("rtc", 128000), ("rtc256", 256000), ("rtc320", 320000)] {
        check_opus(mode, bitrate);
    }
}

// GStreamer 1.24 generates an RSA certificate by default. Give the test
// receiver a fresh P-256 identity so it can answer the sender's ECDSA request.
fn receiver_certificate(pipeline: &gst::Pipeline) -> String {
    let cert = str0m::crypto::from_feature_flags()
        .dtls_provider
        .generate_certificate()
        .unwrap();
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n\
         -----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        glib::base64_encode(&cert.certificate),
        glib::base64_encode(&cert.private_key),
    );
    pipeline.connect_deep_element_added(move |_, _, element| {
        if element.factory().is_some_and(|f| f.name() == "dtlssrtpdec") {
            element.set_property("pem", &pem);
        }
    });
    cert.fingerprint_str()
}

fn check_opus(mode: &str, bitrate: i32) {
    // Use a left-only tone so duplicated mono cannot pass as stereo.
    let gain = Level::default();
    let engine = engine::Engine::default();
    let format = engine::Format {
        mode: mode.to_owned(),
        eq: false,
        native: false,
        video: false,
    };
    let mut frames = engine.subscribe(
        "audiotestsrc is-live=true freq=440 samplesperbuffer=480 ! audio/x-raw,channels=1 ! audiopanorama panorama=-1",
        &format, gain.get(),
    ).unwrap();
    let volume = gain.clone();
    let monitor = Arc::new(crate::network::RtpMonitor::default());
    let priority = mode != "rtc";
    monitor.sharing(true);
    assert_eq!(frames.bitrate(), bitrate);
    let pipeline = gst::parse::launch(concat!(
        "webrtcbin name=peer bundle-policy=max-bundle peer. ! queue ! rtpopusdepay ! opusdec ! ",
        "audioconvert ! audio/x-raw,format=S16LE,rate=48000 ! appsink name=decoded sync=false max-buffers=8 drop=true"
    )).unwrap().downcast::<gst::Pipeline>().unwrap();
    let fingerprint = receiver_certificate(&pipeline);
    let peer = pipeline.by_name("peer").unwrap();
    // Both ends of this test stay on loopback, including offline hosts.
    let receiver_ice = peer.property::<glib::Object>("ice-agent");
    assert!(receiver_ice.emit_by_name::<bool>("add-local-ip-address", &[&"127.0.0.1"]));
    let receiver = Pipeline {
        bus: pipeline.bus().unwrap(),
        endpoint: pipeline.by_name("decoded").unwrap().downcast().unwrap(),
        video: false,
        pipeline,
    };
    receiver.pipeline.set_state(gst::State::Playing).unwrap();
    let (send_offer, receive_offer) = mpsc::channel();
    let (answer, answered) = tokio::sync::oneshot::channel::<String>();
    let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
    let timing = monitor.clone();
    let worker = thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async move {
                let local: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
                let (mut peer, offer) = crate::rtc::Peer::new(local, local.ip(), priority)
                    .await
                    .unwrap();
                timing
                    .high_priority
                    .store(peer.prioritised(), Ordering::Relaxed);
                send_offer.send(offer).unwrap();
                let mut answered = answered;
                let mut waiting = true;
                loop {
                    tokio::select! {
                        _ = &mut stopped => break,
                        result = peer.drive_once() => assert!(result.unwrap(), "WebRTC sender ended"),
                        text = &mut answered, if waiting => {
                            peer.answer(&text.unwrap()).unwrap();
                            waiting = false;
                        }
                        data = frames.next() => {
                            let (packet, _, _) = data.unwrap();
                            peer.write(packet.opus(), packet.ready, &timing).unwrap();
                            frames.update(&engine, &format, volume.get()).unwrap();
                            frames.spectrum(false).unwrap();
                        }
                    }
                }
            });
    });
    let offer = receive_offer.recv_timeout(Duration::from_secs(5)).unwrap();
    let candidates: Vec<_> = offer
        .lines()
        .filter(|line| line.starts_with("a=candidate:"))
        .collect();
    assert!(!candidates.is_empty());
    for candidate in candidates {
        let fields: Vec<_> = candidate.split_whitespace().collect();
        assert_eq!(fields[2].to_lowercase(), "udp");
        assert_eq!(fields[4], "127.0.0.1");
        assert_ne!(fields[5], "0");
    }
    assert!(offer.to_ascii_lowercase().contains("opus/48000/2"));
    assert!(offer.contains("sprop-stereo=1"));
    remote_description(&peer, WebRTCSDPType::Offer, &offer).unwrap();
    local_description(&peer, "answer").unwrap();
    let sdp = wait_for(|| gathered(&peer));
    // webrtcbin hashes the entire custom PEM, including its private key.
    // Advertise the fingerprint of just the certificate presented on the wire.
    let advertised = sdp
        .lines()
        .find(|line| line.starts_with("a=fingerprint:sha-256 "))
        .unwrap();
    let sdp = sdp.replace(advertised, &format!("a=fingerprint:sha-256 {fingerprint}"));
    assert_eq!(monitor.take_report().unwrap().packets, 0);
    answer.send(sdp).unwrap();
    let mut energy = [0u64; 2];
    for _ in 0..10 {
        let pcm = wait_for(|| receiver.packet().unwrap());
        // 480 stereo sample frames per packet at 48 kHz is 10 ms.
        assert_eq!(pcm.data.len(), 480 * 2 * 2);
        for (i, bytes) in pcm.data.as_chunks::<2>().0.iter().enumerate() {
            energy[i % 2] += u64::from(i16::from_le_bytes(*bytes).unsigned_abs()).pow(2);
        }
    }
    let timing = monitor.take_report().unwrap();
    assert!(timing.packets >= 10);
    assert_eq!(timing.high_priority, priority);
    assert!(
        energy[0] > 100 * energy[1],
        "{mode} channel energy {energy:?}"
    );
    // Let any old packets and the Opus filter tail drain. Both transitions
    // must reach the receiver on the same live, negotiated connection.
    for percent in [0, 100] {
        gain.set(percent);
        wait_for(|| {
            let pcm = receiver.packet().unwrap()?;
            let peak = pcm
                .data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| i16::from_le_bytes(*bytes).unsigned_abs())
                .max()?;
            ((percent == 0 && peak < 32) || (percent == 100 && peak > 4000)).then_some(())
        });
    }
    stop.send(()).unwrap();
    worker.join().unwrap();
}

#[test]
fn packets() {
    for (mode, video) in [
        ("music", true),
        ("ima", true),
        ("ima", false),
        ("pcm", false),
        ("pcm24", false),
        ("flac", false),
    ] {
        let gain = Level::default();
        let p = Pipeline::with_volume(
            "audiotestsrc is-live=true samplesperbuffer=480",
            mode,
            video,
            gain.clone(),
        )
        .unwrap();
        let mut total = 0;
        for _ in 0..25 {
            let Some(b) = p.packet().unwrap() else {
                continue;
            };
            let frames = protocol::sample_frames(mode, &b.data).unwrap();
            assert_eq!(
                frames,
                match mode {
                    "ima" if video => 505,
                    "ima" => 1017,
                    "flac" => 1024,
                    _ => 480,
                }
            );
            assert!(b.data.iter().any(|&v| v != 0));
            assert_eq!(b.age_ms.is_some(), video);
            total += b.data.len()
        }
        assert!(total > 0);
        // Silence must keep flowing so the transport stays connected.
        gain.set(0);
        for _ in 0..8 {
            let packet = p.packet().unwrap().unwrap();
            protocol::sample_frames(mode, &packet.data).unwrap();
        }
        println!("{mode}: {total} bytes");
    }
}
#[test]
fn spectrum() {
    for (wave, loud) in [("sine", true), ("silence", false)] {
        let p = Pipeline::new(
            &format!("audiotestsrc is-live=true wave={wave} freq=440"),
            "ima",
            false,
        )
        .unwrap();
        let mut seen = false;
        for _ in 0..28 {
            p.packet().unwrap();
            if let Some(levels) = p.check().unwrap() {
                seen = true;
                assert_eq!(levels.iter().any(|x| *x > 35), loud);
                if loud {
                    assert!(levels[8] > 30 || levels[9] > 30)
                }
            }
        }
        assert!(seen);
    }
}
#[test]
fn invalid_input() {
    assert!(Pipeline::new("notavalidsource", "ima", false).is_err());
    assert!(Pipeline::new("audiotestsrc", "invalid", false).is_err());
    assert!(Pipeline::new("audiotestsrc", "rtc999", false).is_err());
    assert!(protocol::sample_frames("pcm24", &[0; 4]).is_err());
    assert!(protocol::sample_frames("flac", b"fLaC").is_err());
}
