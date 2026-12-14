// No STUN/TURN services. Only exchange UDP with the private signaling peer.
use crate::{audio::Packet, network, transport::RtpMonitor, Result};
use std::{
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use str0m::{
    change::{SdpAnswer, SdpPendingOffer},
    format::Codec,
    media::{Direction, MediaKind, Mid},
    net::{Protocol, Receive},
    Candidate, Event, IceConnectionState, Input, Output, Rtc,
};
use tokio::net::UdpSocket;

pub struct Peer {
    rtc: Rtc,
    mid: Mid,
    priority: bool,
    socket: UdpSocket,
    local: SocketAddr,
    remote: IpAddr,
    pending: Option<SdpPendingOffer>,
    elapsed: Duration,
}

impl Peer {
    pub async fn new(
        address: SocketAddr,
        remote: IpAddr,
        request_priority: bool,
    ) -> Result<(Self, String)> {
        let socket = UdpSocket::bind(address).await.map_err(|e| e.to_string())?;
        let local = socket.local_addr().map_err(|e| e.to_string())?;
        let mut rtc = Rtc::builder()
            .clear_codecs()
            .enable_opus(true, false)
            .build(Instant::now());
        rtc.add_local_candidate(Candidate::host(local, "udp").map_err(|e| e.to_string())?)
            .ok_or("Invalid WebRTC address")?;
        let mut change = rtc.sdp_api();
        let mid = change.add_media(MediaKind::Audio, Direction::SendOnly, None, None, None);
        let (offer, pending) = change.apply().ok_or("Could not offer audio")?;
        Ok((
            Self {
                rtc,
                mid,
                priority: request_priority
                    && network::request_priority((&socket).into(), network::EF),
                socket,
                local,
                remote,
                pending: Some(pending),
                elapsed: Duration::ZERO,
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
        }
        Ok(())
    }

    pub fn prioritised(&self) -> bool {
        self.priority
    }

    pub fn write(&mut self, packet: Packet, monitor: &RtpMonitor) -> Result<()> {
        if !self.rtc.is_connected() || packet.captured.elapsed() > Duration::from_millis(100) {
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
            .write(pt, Instant::now(), self.elapsed.into(), packet.data)
            .map_err(|e| e.to_string())?;
        monitor.packet();
        self.elapsed += Duration::from_millis(10);
        Ok(())
    }

    // Cancellation-safe between socket reads. Drain each synchronous set of
    // outputs before awaiting new audio, network activity or a timer.
    pub async fn drive(&mut self) -> Result<()> {
        let mut buf = [0u8; 2048];
        loop {
            let deadline = match self.rtc.poll_output().map_err(|e| e.to_string())? {
                Output::Timeout(at) => at,
                Output::Transmit(tx) => {
                    if tx.destination.ip() == self.remote {
                        self.socket
                            .send_to(&tx.contents, tx.destination)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    continue;
                }
                Output::Event(Event::IceConnectionStateChange(
                    IceConnectionState::Disconnected,
                )) => return Err("WebRTC disconnected".into()),
                Output::Event(_) => continue,
            };
            let input = tokio::select! {
                _ = tokio::time::sleep_until(deadline.into()) => Input::Timeout(Instant::now()),
                received = self.socket.recv_from(&mut buf) => {
                    let (n, source) = received.map_err(|e| e.to_string())?;
                    if source.ip() != self.remote {
                        continue;
                    }
                    let Ok(contents) = buf[..n].try_into() else { continue };
                    Input::Receive(Instant::now(), Receive {
                        proto: Protocol::Udp,
                        source,
                        destination: self.local,
                        contents,
                    })
                }
            };
            self.rtc.handle_input(input).map_err(|e| e.to_string())?;
        }
    }
}
