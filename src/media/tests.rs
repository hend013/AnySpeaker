use super::*;
use crate::protocol;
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
        let p = Pipeline::new(
            "audiotestsrc is-live=true samplesperbuffer=480",
            mode,
            video,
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
            if video {
                assert!(b.age_ms.is_some());
            }
            total += b.data.len()
        }
        assert!(total > 0);
        println!("{mode}: {total} bytes");
    }
}
#[test]
fn rtc() {
    let p = Pipeline::new("audiotestsrc is-live=true", "rtc", false).unwrap();
    let rtp = Arc::new(crate::network::RtpMonitor::default());
    rtp.sharing(true);
    p.monitor_rtp(rtp.clone(), false);
    for _ in 0..100 {
        if p.begin_offer().unwrap() {
            // The live source keeps producing frames during negotiation.
            // None should be queued to send before there's a receiver.
            thread::sleep(Duration::from_millis(80));
            assert_eq!(rtp.take_report().unwrap().packets, 0);
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("No offer")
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
