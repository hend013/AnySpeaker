// No STUN/TURN services. Only exchange UDP with the private signaling peer.
use crate::{protocol::MAX_DEVICES, transport::RtpMonitor, Result};
use socket2::SockRef;
use std::{
    io::{self, ErrorKind},
    net::{IpAddr, SocketAddr, UdpSocket},
    os::fd::AsRawFd,
    sync::{Arc, Mutex, Weak},
    thread,
    time::{Duration, Instant},
};
use str0m::{
    change::{SdpAnswer, SdpPendingOffer},
    format::{Codec, FormatParams},
    ice::StunMessage,
    media::{Direction, Frequency, MediaKind, Mid},
    net::{Protocol, Receive},
    Candidate, Event, IceConnectionState, Input, Output, Rtc,
};
use tokio::sync::mpsc;

// GTK runs each capture on its own runtime. A port belongs to the process
// so its reader survives the runtime that accepted the first listener.
static PORTS: Mutex<Vec<Port>> = Mutex::new(Vec::new());
type Datagram = (SocketAddr, Arc<[u8]>);
type Listener = (IpAddr, mpsc::Sender<Datagram>);
type Listeners = Arc<Mutex<Vec<Listener>>>;

// Optional local startup tracing for a single troubleshooting launch.
// Only fixed stage names go to stderr. Never log SDP, IPs or credentials.
fn trace_setup(stage: &'static str) {
    if std::env::var_os("ANYSPEAKER_TRACE_WEBRTC").as_deref() == Some(std::ffi::OsStr::new("1")) {
        eprintln!("AnySpeaker WebRTC {stage}");
    }
}

struct Port {
    local: SocketAddr,
    socket: Arc<UdpSocket>,
    priority: bool,
    listeners: Listeners,
    stop: io::PipeWriter,
    reader: thread::JoinHandle<()>,
}

impl Port {
    fn open(address: SocketAddr, request_priority: bool, first: Listener) -> std::io::Result<Self> {
        let socket = Arc::new(UdpSocket::bind(address)?);
        let local = socket.local_addr()?;
        let sock = SockRef::from(socket.as_ref());
        const EF: u32 = 46;
        let priority = request_priority
            && sock.set_tos_v4(EF << 2).is_ok()
            && sock.tos_v4().is_ok_and(|tos| tos >> 2 == EF);
        // Wake the reader explicitly on shutdown instead of polling every
        // 20 ms, including when a peer resyncs on the same port.
        socket.set_nonblocking(true)?;
        let (closed, stop) = io::pipe()?;
        let listeners = Arc::new(Mutex::new(vec![first]));
        let reader = thread::Builder::new().name("WebRTC UDP".into()).spawn({
            let socket = socket.clone();
            let listeners = listeners.clone();
            move || Self::receive(socket, listeners, closed)
        })?;
        Ok(Self {
            local,
            socket,
            priority,
            listeners,
            stop,
            reader,
        })
    }

    fn receive(socket: Arc<UdpSocket>, listeners: Listeners, closed: io::PipeReader) {
        let mut buf = [0; 2048];
        let mut fds = [socket.as_raw_fd(), closed.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        loop {
            // SAFETY: both descriptors remain owned here and poll may only
            // modify the two entries in this stack array.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) } < 0 {
                if io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                    continue;
                }
                listeners.lock().unwrap().clear();
                return;
            }
            if fds[1].revents != 0 {
                return; // Dropping the sole stop writer signals POLLHUP.
            }
            let result = socket.recv_from(&mut buf);
            let mut peers = listeners.lock().unwrap();
            if peers.is_empty() {
                return;
            }
            let (n, source) = match result {
                Ok(packet) => packet,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::TimedOut
                            | ErrorKind::WouldBlock
                            | ErrorKind::Interrupted
                            | ErrorKind::ConnectionRefused
                    ) =>
                {
                    continue
                }
                Err(_) => {
                    peers.clear(); // wake all blocked receivers on socket failure
                    return;
                }
            };
            let mut packet = None;
            for (ip, tx) in peers.iter() {
                if *ip == source.ip() {
                    let bytes: &Arc<[u8]> = packet.get_or_insert_with(|| Arc::from(&buf[..n]));
                    // A slow receiver can lose UDP packets without stalling the others.
                    let _ = tx.try_send((source, bytes.clone()));
                }
            }
        }
    }
}

struct Endpoint {
    local: SocketAddr,
    remote: IpAddr,
    priority: bool,
    socket: Weak<UdpSocket>,
    incoming: mpsc::Receiver<Datagram>,
    first_check: bool,
}

impl Endpoint {
    fn bind(address: SocketAddr, remote: IpAddr, request_priority: bool) -> Result<Self> {
        if !matches!((address.ip(), remote), (IpAddr::V4(local), IpAddr::V4(peer))
            if (local.is_private() && peer.is_private()) || (local.is_loopback() && peer.is_loopback()))
        {
            return Err("WebRTC requires a private network".into());
        }
        let (tx, incoming) = mpsc::channel(64);
        let mut ports = PORTS.lock().unwrap();
        let port = match ports.iter().find(|p| p.local == address) {
            Some(port) => {
                let mut listeners = port.listeners.lock().unwrap();
                if listeners.is_empty() || port.reader.is_finished() {
                    return Err("WebRTC socket closed".into());
                }
                if listeners.len() >= MAX_DEVICES {
                    return Err("Too many WebRTC listeners".into());
                }
                listeners.push((remote, tx));
                port
            }
            None => {
                ports.push(
                    Port::open(address, request_priority, (remote, tx))
                        .map_err(|e| e.to_string())?,
                );
                ports.last().unwrap()
            }
        };
        Ok(Self {
            local: port.local,
            remote,
            priority: port.priority,
            socket: Arc::downgrade(&port.socket),
            incoming,
            first_check: true,
        })
    }

    fn send(&self, data: &[u8], destination: SocketAddr) -> Result<()> {
        if destination.ip() != self.remote {
            return Ok(());
        }
        let socket = self.socket.upgrade().ok_or("WebRTC socket closed")?;
        match socket.send_to(data, destination) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    async fn input(&mut self, rtc: &mut Rtc, deadline: Instant) -> Result<()> {
        loop {
            let bytes;
            let input = tokio::select! {
                _ = tokio::time::sleep_until(deadline.into()) => Input::Timeout(Instant::now()),
                received = self.incoming.recv() => {
                    let (source, packet) = received.ok_or("WebRTC socket closed")?;
                    bytes = packet;
                    let Ok(rx) = Receive::new(Protocol::Udp, source, self.local, &bytes) else { continue };
                    let input = Input::Receive(Instant::now(), rx);
                    // Two tabs can share an IP. Check the ICE credentials before
                    // letting the first packet determine this peer's role.
                    if !rtc.accepts(&input) {
                        continue;
                    }
                    if std::mem::take(&mut self.first_check) {
                        trace_setup("received an authenticated UDP packet");
                        // Some WebKit receivers start as the controlling agent.
                        // After a role-conflict reply they can keep nominating
                        // as the controlled agent, leaving ICE stuck checking.
                        if StunMessage::parse(&bytes).is_ok_and(|check| {
                            check.is_binding_request() && check.ice_controlling().is_some()
                        }) {
                            rtc.direct_api().set_ice_controlling(false);
                        }
                    }
                    input
                }
            };
            return rtc.handle_input(input).map_err(|e| e.to_string());
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let mut ports = PORTS.lock().unwrap();
        self.incoming.close();
        let Some(index) = ports
            .iter()
            .position(|p| Arc::as_ptr(&p.socket) == self.socket.as_ptr())
        else {
            return;
        };
        let mut peers = ports[index].listeners.lock().unwrap();
        peers.retain(|(_, tx)| !tx.is_closed());
        if peers.is_empty() {
            drop(peers);
            // Hold the registry lock until the last socket handle is gone, so
            // an immediate resync can bind the same port without a race.
            let port = ports.swap_remove(index);
            drop(port.stop);
            let _ = port.reader.join();
        }
    }
}

// Two 10 ms audio frames of scheduling slack. Sending older frames in a
// burst only pushes delay into the phone's jitter buffer.
pub const MAX_QUEUE: Duration = Duration::from_millis(20);

pub struct Peer {
    rtc: Rtc,
    mid: Mid,
    socket: Endpoint,
    pending: Option<SdpPendingOffer>,
    elapsed: Duration,
    deadline: Instant,
}

// Browsers can mask host addresses with mDNS. str0m's SDP parser skips
// those candidates, leaving ICE dependent on unsolicited inbound UDP.
// Try their ports only on the private signalling peer, without a DNS lookup.
fn mdns_candidate(line: &str, remote: IpAddr) -> Option<Candidate> {
    let candidate = line.strip_prefix("a=candidate:")?;
    let mut fields: Vec<_> = candidate.split_whitespace().collect();
    let [_, "1", protocol, _, host, _, "typ", "host", ..] = fields.as_slice() else {
        return None;
    };
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if !protocol.eq_ignore_ascii_case("udp") || name.strip_suffix(".local")?.is_empty() {
        return None;
    }
    let ip = remote.to_string();
    fields[4] = &ip;
    let candidate = Candidate::from_sdp_string(&format!("candidate:{}", fields.join(" "))).ok()?;
    (candidate.addr().port() != 0).then_some(candidate)
}

impl Peer {
    pub async fn new(
        address: SocketAddr,
        remote: IpAddr,
        request_priority: bool,
    ) -> Result<(Self, String)> {
        let socket = Endpoint::bind(address, remote, request_priority)?;
        let mut config = Rtc::builder().clear_codecs();
        config.codec_config().add_config(
            111.into(),
            None,
            Codec::Opus,
            Frequency::FORTY_EIGHT_KHZ,
            Some(2),
            FormatParams {
                min_p_time: Some(10),
                use_inband_fec: Some(true),
                sprop_stereo: Some(true),
                ..Default::default()
            },
        );
        let mut rtc = config.build(Instant::now());
        rtc.add_local_candidate(Candidate::host(socket.local, "udp").map_err(|e| e.to_string())?)
            .ok_or("Invalid WebRTC address")?;
        Self::drain(&mut rtc, &socket)?;
        let mut change = rtc.sdp_api();
        let mid = change.add_media(MediaKind::Audio, Direction::SendOnly, None, None, None);
        let (offer, pending) = change.apply().ok_or("Could not offer audio")?;
        trace_setup("created an offer");
        let deadline = Self::drain(&mut rtc, &socket)?;
        Ok((
            Self {
                rtc,
                mid,
                socket,
                pending: Some(pending),
                elapsed: Duration::ZERO,
                deadline,
            },
            offer.to_sdp_string(),
        ))
    }

    pub fn answer(&mut self, text: &str) -> Result<()> {
        if let Some(pending) = self.pending.take() {
            let answer = SdpAnswer::from_sdp_string(text).map_err(|e| e.to_string())?;
            self.rtc
                .sdp_api()
                .accept_answer(pending, answer)
                .map_err(|e| e.to_string())?;
            self.deadline = Self::drain(&mut self.rtc, &self.socket)?;
            let remote = self.socket.remote;
            let mut has_address = text.lines().any(|line| {
                let Some(raw) = line.strip_prefix("a=candidate:") else {
                    return false;
                };
                let mut fields = raw.split_whitespace();
                fields.nth(1) == Some("1")
                    && fields.next().is_some_and(|p| p.eq_ignore_ascii_case("udp"))
                    && fields.nth(1).and_then(|ip| ip.parse::<IpAddr>().ok()) == Some(remote)
            });
            for candidate in text.lines().filter_map(|line| mdns_candidate(line, remote)) {
                has_address = true;
                self.rtc.add_remote_candidate(candidate);
                self.deadline = Self::drain(&mut self.rtc, &self.socket)?;
            }
            trace_setup(if has_address {
                "accepted an answer with a matching UDP candidate"
            } else {
                "accepted an answer without a matching UDP candidate"
            });
        }
        Ok(())
    }

    pub fn prioritised(&self) -> bool {
        self.socket.priority
    }

    pub fn is_connected(&self) -> bool {
        self.pending.is_none() && self.rtc.is_alive() && self.rtc.is_connected()
    }

    pub fn write(
        &mut self,
        data: impl Into<Arc<[u8]>>,
        captured: Instant,
        monitor: &RtpMonitor,
    ) -> Result<()> {
        if !self.is_connected() || captured.elapsed() > MAX_QUEUE {
            return Ok(());
        }
        let writer = self
            .rtc
            .writer(self.mid)
            .ok_or("No negotiated audio track")?;
        let pt = writer
            .payload_params()
            .find(|p| p.spec().codec == Codec::Opus)
            .ok_or("Receiver did not accept Opus")?
            .pt();
        writer
            .write(pt, Instant::now(), self.elapsed.into(), data)
            .map_err(|e| e.to_string())?;
        monitor.packet();
        self.elapsed += Duration::from_millis(10);
        self.deadline = Self::drain(&mut self.rtc, &self.socket)?;
        Ok(())
    }

    // str0m requires a complete drain after each mutation. Do this before
    // returning to select!, which can pick another audio frame immediately.
    fn drain(rtc: &mut Rtc, socket: &Endpoint) -> Result<Instant> {
        loop {
            match rtc.poll_output().map_err(|e| e.to_string())? {
                Output::Timeout(at) if rtc.is_alive() => return Ok(at),
                // A browser resync can close DTLS just before its command
                // arrives on the signalling socket. Give it time to do so.
                Output::Timeout(_) => return Ok(Instant::now() + Duration::from_secs(1)),
                Output::Transmit(tx) => {
                    socket.send(&tx.contents, tx.destination)?;
                }
                Output::Event(Event::IceConnectionStateChange(
                    IceConnectionState::Disconnected,
                )) => return Err("WebRTC disconnected".into()),
                Output::Event(Event::Connected) => trace_setup("established secure media"),
                Output::Event(_) => (),
            }
        }
    }

    // Process one input and all its output so negotiation can observe the
    // connected state immediately. False means the peer has shut down.
    pub async fn drive_once(&mut self) -> Result<bool> {
        if !self.rtc.is_alive() {
            tokio::time::sleep_until(self.deadline.into()).await;
            return Ok(false);
        }
        self.socket.input(&mut self.rtc, self.deadline).await?;
        self.deadline = Self::drain(&mut self.rtc, &self.socket)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use str0m::change::SdpOffer;
    use tokio::time::timeout;

    fn loopback() -> SocketAddr {
        "127.0.0.1:0".parse().unwrap()
    }

    #[test]
    fn mdns_only_substitutes_the_peer_for_udp_host_candidates() {
        let ip = "192.168.1.30".parse().unwrap();
        let parse = |fields| mdns_candidate(&format!("a=candidate:1 {fields}"), ip);
        let candidate =
            parse("1 UDP 123 phone.LOCAL. 49500 typ host generation 0 ufrag phone").unwrap();
        assert_eq!(candidate.addr(), SocketAddr::new(ip, 49500));
        assert_eq!(candidate.ufrag(), Some("phone"));
        for other in [
            "1 udp 123 192.168.1.31 49500 typ host",
            "1 udp 123 phone.local.example 49500 typ host",
            "1 tcp 123 phone.local 9 typ host tcptype active",
            "1 udp 123 phone.local 49500 typ relay",
            "2 udp 123 phone.local 49500 typ host",
            "1 udp 123 phone.local 0 typ host",
            "1 udp 123 phone.local 70000 typ host",
        ] {
            assert!(parse(other).is_none(), "{other}");
        }
    }

    #[tokio::test]
    async fn isolated_queues_and_last_listener_releases_port() {
        let ip = loopback().ip();
        let first = Endpoint::bind(loopback(), ip, true).unwrap();
        let local = first.local;
        let mut active = Endpoint::bind(local, ip, true).unwrap();
        assert_eq!(first.priority, active.priority);
        let mut other = Endpoint::bind(local, "127.0.0.2".parse().unwrap(), true).unwrap();
        let rest: Vec<_> = (3..MAX_DEVICES)
            .map(|_| Endpoint::bind(local, ip, true).unwrap())
            .collect();
        assert!(Endpoint::bind(local, ip, true).is_err());
        let sender = UdpSocket::bind(loopback()).unwrap();
        // Fill the other same-IP queues while this listener keeps consuming.
        timeout(Duration::from_secs(3), async {
            for i in 0..80u8 {
                sender.send_to(&[i], local).unwrap();
                let (_, packet) = active.incoming.recv().await.unwrap();
                assert_eq!(&*packet, &[i]);
            }
        })
        .await
        .unwrap();
        assert!(other.incoming.try_recv().is_err());
        drop((first, rest, other));
        assert!(UdpSocket::bind(local).is_err());
        drop(active);
        let rebound = Endpoint::bind(local, ip, false).unwrap();
        assert!(!rebound.priority);
        drop(rebound);
        UdpSocket::bind(local).unwrap();
    }

    #[test]
    fn idle_reader_releases_port_without_a_datagram() {
        let (done, wait) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut address = loopback();
            for _ in 0..16 {
                let endpoint = Endpoint::bind(address, address.ip(), false).unwrap();
                address = endpoint.local;
                // Allow the reader to block before closing the last listener.
                thread::sleep(Duration::from_millis(2));
                drop(endpoint);
            }
            UdpSocket::bind(address).unwrap();
            done.send(()).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
    }

    struct Receiver {
        rtc: Rtc,
        socket: Endpoint,
    }

    impl Receiver {
        fn answer(offer: &str, address: SocketAddr, ice_lite: bool) -> (Self, String) {
            let socket = Endpoint::bind(address, loopback().ip(), false).unwrap();
            let mut rtc = Rtc::builder()
                .set_ice_lite(ice_lite)
                .clear_codecs()
                .enable_opus(true, false)
                .build(Instant::now());
            rtc.add_local_candidate(Candidate::host(socket.local, "udp").unwrap())
                .unwrap();
            Peer::drain(&mut rtc, &socket).unwrap();
            let answer = rtc
                .sdp_api()
                .accept_offer(SdpOffer::from_sdp_string(offer).unwrap())
                .unwrap();
            (Self { rtc, socket }, answer.to_sdp_string())
        }

        async fn packet(&mut self) -> Arc<[u8]> {
            loop {
                match self.rtc.poll_output().unwrap() {
                    Output::Timeout(at) => self.socket.input(&mut self.rtc, at).await.unwrap(),
                    Output::Transmit(tx) => self.socket.send(&tx.contents, tx.destination).unwrap(),
                    Output::Event(Event::MediaData(data)) => return data.data,
                    Output::Event(_) => (),
                }
            }
        }

        async fn check_audio(&mut self, sender: &mut Peer, tag: u8) {
            let monitor = RtpMonitor::default();
            let mut tick = tokio::time::interval(Duration::from_millis(10));
            let frame = [0xf4, 0xff, tag];
            loop {
                tokio::select! {
                    _ = tick.tick() => sender.write(frame.to_vec(), Instant::now(), &monitor).unwrap(),
                    result = sender.drive_once() => assert!(result.unwrap(), "Sender stopped"),
                    packet = self.packet() => {
                        assert_eq!(&*packet, &frame);
                        return;
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn controlling_browser_can_nominate_without_a_role_conflict() {
        str0m::crypto::from_feature_flags().install_process_default();
        let (mut pc, offer) = Peer::new(loopback(), loopback().ip(), false).await.unwrap();
        let (mut browser, answer) = Receiver::answer(&offer, loopback(), false);
        let local = pc.rtc.direct_api().local_ice_credentials();
        let remote = browser.rtc.direct_api().local_ice_credentials();
        let name = format!("{}:{}", local.ufrag, remote.ufrag);
        // WebKit can check the offered candidate before its answer arrives.
        // A zero tie-breaker always loses a simultaneous controlling election.
        let id = str0m::ice::TransId::new();
        let request = StunMessage::binding_request(&name, id, true, 0, 123, true);
        let mut packet = [0; 512];
        let hmac = str0m::crypto::from_feature_flags().sha1_hmac_provider;
        let size = request
            .to_bytes(Some(local.pass.as_bytes()), &mut packet, |key, data| {
                hmac.sha1_hmac(key, data)
            })
            .unwrap();
        browser
            .socket
            .send(&packet[..size], pc.socket.local)
            .unwrap();
        timeout(Duration::from_secs(2), async {
            while pc.socket.first_check {
                assert!(pc.drive_once().await.unwrap());
            }
            pc.answer(&answer).unwrap();
            loop {
                tokio::select! {
                    result = pc.drive_once() => assert!(result.unwrap(), "Sender stopped"),
                    packet = browser.socket.incoming.recv() => {
                        let (_, data) = packet.unwrap();
                        let reply = StunMessage::parse(&data).unwrap();
                        if reply.trans_id() == id {
                            assert!(reply.is_successful_binding_response(), "{:?}", reply.error_code());
                            break;
                        }
                    }
                }
            }
        }).await.expect("No reply to the controlling browser");
    }

    #[tokio::test]
    async fn sender_can_initiate_ice_for_a_browser_with_an_mdns_address() {
        str0m::crypto::from_feature_flags().install_process_default();
        let remote: SocketAddr = "127.0.0.2:0".parse().unwrap();
        let (mut sender, offer) = Peer::new(loopback(), remote.ip(), false).await.unwrap();
        // ICE Lite only replies to checks. This models a LAN where no
        // unsolicited UDP from the phone reaches the PC.
        let (mut browser, answer) = Receiver::answer(&offer, remote, true);
        let port = browser.socket.local.port();
        let masked = answer.replace(
            &format!(" {} {port} typ host", remote.ip()),
            &format!(" phone.local {port} typ host"),
        );
        assert!(masked.contains("phone.local"));
        sender.answer(&masked).unwrap();
        timeout(Duration::from_secs(5), async {
            // As in the desktop worker, allow no capture ticks or other
            // application timers to advance the handshake.
            while !sender.is_connected() {
                tokio::select! {
                    alive = sender.drive_once() => assert!(alive.unwrap()),
                    _ = browser.packet() => panic!("Audio before connection"),
                }
            }
            browser.check_audio(&mut sender, 1).await;
        })
        .await
        .expect("PC could not initiate ICE with the masked browser");
    }

    #[tokio::test]
    async fn two_same_ip_peers_negotiate_and_receive_independent_audio() {
        str0m::crypto::from_feature_flags().install_process_default();
        let ip = loopback().ip();
        let (mut a, offer_a) = Peer::new(loopback(), ip, false).await.unwrap();
        let local = a.socket.local;
        let (mut b, offer_b) = Peer::new(local, ip, false).await.unwrap();
        assert!(offer_a.contains("sprop-stereo=1"));
        let (mut first, answer_a) = Receiver::answer(&offer_a, loopback(), false);
        let (mut second, answer_b) = Receiver::answer(&offer_b, loopback(), false);
        a.answer(&answer_a).unwrap();
        b.answer(&answer_b).unwrap();
        timeout(Duration::from_secs(5), async {
            tokio::join!(first.check_audio(&mut a, 1), second.check_audio(&mut b, 2));
            drop((first, a));
            second.check_audio(&mut b, 2).await;
        })
        .await
        .unwrap();
    }
}
