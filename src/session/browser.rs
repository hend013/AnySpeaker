//! End-to-end playback with simultaneous real WebRTC receivers on a private sound server.
use super::{poll, stop, State, StopReason};
use crate::{browser_tests::Probe, player, serve_page, ui};
use gst::prelude::*;
use soup::prelude::ServerExt;
use std::{
    net::{SocketAddr, TcpListener},
    time::{Duration, Instant},
};

#[test]
#[ignore = "run with ANYSPEAKER_CHROME set via tests/desktop.sh"]
fn simultaneous_webrtc() {
    let dir = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{dir}/pulse/native")
    );
    gtk::init().unwrap();
    gst::init().unwrap();
    check_blocked_autoplay();
    let tone = gst::parse_launch(
        "audiotestsrc is-live=true freq=440 volume=0.1 ! audioconvert ! pulsesink",
    )
    .unwrap();
    tone.set_state(gst::State::Playing).unwrap();
    let state = State::default();
    let master = state.borrow().master.clone();
    let _watch = master.watch();
    let mut probe = Probe::new();
    let (origin, server) = serve_probe(&state, &probe);
    let count = crate::protocol::MAX_DEVICES;
    // Use only the test's private session bus and mock media player.
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
    let (owner, objects, calls) = crate::remote::mock(&bus);
    probe.launch(&format!("{origin}/test/?v=3&listeners={count}"));
    glib::MainContext::default().block_on(async {
        let start = Instant::now();
        let mut peak = 0;
        let mut round_trip = 0;
        while !probe.received() {
            let _ = poll(&state);
            let devices = state.borrow().devices();
            for device in devices {
                if device.label == "Privacy test" {
                    state.borrow_mut().sharing.set_enabled(false);
                } else if device.label == "Disconnect test" {
                    assert!(device.playing);
                    stop(&state, StopReason::RemoveDevice(device.number));
                } else if device.label == "Studio phone" {
                    // Wait for the actual isolated sound server to apply the
                    // browser write, then emulate the PC's volume keys.
                    match (round_trip, master.get()) {
                        (0, 95) if system_volume_is(95) => {
                            assert_eq!(device.level.get(), 100);
                            device.level.set(82);
                            crate::run("pactl", &["set-sink-volume", "@DEFAULT_SINK@", "70%"])
                                .unwrap();
                            round_trip = 1;
                        }
                        (1, 75) if system_volume_is(75) => {
                            assert_eq!(device.level.get(), 82);
                            master.set(95);
                            round_trip = 2;
                        }
                        _ => {}
                    }
                } else {
                    assert_eq!(device.level.get(), 100);
                }
            }
            peak = peak.max(state.borrow().live().filter(|a| a.rtp.is_some()).count());
            assert!(
                start.elapsed() < Duration::from_secs(27),
                "Browser timeout. Paired/playing {:?}, codec {}, peak WebRTC streams {peak}",
                state.borrow().counts(),
                state.borrow().status()
            );
            glib::timeout_future(Duration::from_millis(10)).await;
        }
        assert_eq!(round_trip, 2);
        assert!(!state.borrow().sharing.enabled());
        assert_eq!(calls.try_recv().unwrap(), "SetPosition:45000");
        assert_eq!(calls.try_recv().unwrap(), "Next");
        assert!(calls.try_recv().is_err());
        assert_eq!(peak, count);
        assert_eq!(state.borrow().counts(), (count - 1, count - 1));
        drop(probe);
        let start = Instant::now();
        while !state.borrow().active.is_empty() || !state.borrow().pairs.is_empty() {
            let _ = poll(&state);
            assert!(start.elapsed() < Duration::from_secs(10));
            glib::timeout_future(Duration::from_millis(10)).await;
        }
    });
    for id in objects {
        bus.unregister_object(id).unwrap();
    }
    gio::bus_unown_name(owner);
    tone.set_state(gst::State::Null).unwrap();
    ServerExt::disconnect(&server);
    assert_eq!(
        crate::run("pactl", &["get-default-sink"]).unwrap(),
        "isolated_test_output"
    );
    assert!(system_volume_is(100));
}

fn system_volume_is(percent: u8) -> bool {
    let expected = format!("{percent}%");
    crate::run("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
        .unwrap()
        .split_whitespace()
        .filter(|field| *field == expected)
        .count()
        == 2
}

fn check_blocked_autoplay() {
    let state = State::default();
    let mut probe = Probe::new();
    let (origin, server) = serve_probe(&state, &probe);
    probe.launch_with_autoplay(&format!("{origin}/test/?blocked"), false);
    glib::MainContext::default().block_on(async {
        let start = Instant::now();
        while !probe.received() {
            let _ = poll(&state);
            assert!(
                state.borrow().active.is_empty(),
                "A blocked browser started capture"
            );
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Blocked autoplay did not settle on Play. Paired/playing {:?}",
                state.borrow().counts()
            );
            glib::timeout_future(Duration::from_millis(10)).await;
        }
    });
    assert_eq!(state.borrow().counts(), (1, 0));
    assert!(state.borrow().active.is_empty());
    assert_eq!(
        crate::run("pactl", &["get-default-sink"]).unwrap(),
        "isolated_test_output"
    );
    drop(probe);
    ServerExt::disconnect(&server);
}

fn serve_probe(state: &State, probe: &Probe) -> (String, soup::Server) {
    let page = probe.page(player::page("Test computer"), false);
    let SocketAddr::V4(local) = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
    else {
        unreachable!()
    };
    let origin = format!("http://{local}");
    let server = serve_page(
        &origin,
        local,
        "/test/",
        state.clone(),
        ui::direct_capture_option(),
        ui::wifi_priority_option(),
        move |_| page.clone(),
    );
    server
        .listen_local(local.port().into(), soup::ServerListenOptions::IPV4_ONLY)
        .unwrap();
    (origin, server)
}
