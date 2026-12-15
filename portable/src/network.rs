//! Keep a duplicate handle to the active WebSocket for local socket statistics.
//! Sharing diagnostics is separate from displaying these counters in the UI.
use crate::transport::Snapshot;
pub use crate::transport::{StageReport, Stages};
use axum::{extract::connect_info::Connected, serve::IncomingStream};
use socket2::SockRef;
use std::{net::SocketAddr, sync::Arc};
use tokio::net::TcpListener;

pub type Socket = Arc<socket2::Socket>;

#[derive(Clone)]
pub struct Connection {
    pub remote: SocketAddr,
    pub tcp: Option<Socket>,
}

impl Connected<IncomingStream<'_, TcpListener>> for Connection {
    fn connect_info(stream: IncomingStream<'_, TcpListener>) -> Self {
        let socket = SockRef::from(stream.io());
        let _ = socket.set_tcp_nodelay(true);
        Self {
            remote: *stream.remote_addr(),
            tcp: socket.try_clone().ok().map(Arc::new),
        }
    }
}

pub fn sample(socket: &Socket) -> Option<Snapshot> {
    crate::transport::linux_sample(socket.as_ref())
}

// Linux applies DSCP to the socket for its lifetime. Priority is best effort.
pub const CS4: u32 = 32;

pub fn request_priority(socket: SockRef<'_>, dscp: u32) -> bool {
    socket.set_tos_v4(dscp << 2).is_ok() && socket.tos_v4().is_ok_and(|tos| tos >> 2 == dscp)
}
