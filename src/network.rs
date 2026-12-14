//! Adapter for a GTK WebSocket.
pub use crate::transport::*;
use gio::prelude::*;
use soup::WebsocketConnection;
pub type Socket = gio::Socket;
pub fn sample(socket: &Socket) -> Option<Snapshot> {
    linux_sample(socket)
}

fn connection(ws: &WebsocketConnection) -> Option<gio::Socket> {
    let mut stream = ws.io_stream()?;
    // Some versions of libsoup wrap the GSocketConnection in a SoupIOStream.
    // Fail open for other implementations without the base-iostream property.
    if !stream.is::<gio::SocketConnection>() {
        stream.find_property("base-iostream")?;
        stream = stream
            .property_value("base-iostream")
            .get::<Option<gio::IOStream>>()
            .ok()??;
    }
    Some(stream.downcast::<gio::SocketConnection>().ok()?.socket())
}

impl Monitor {
    pub fn new(ws: &WebsocketConnection) -> Self {
        let socket = connection(ws);
        let priority = socket
            .as_ref()
            .and_then(|s| s.option(libc::IPPROTO_IP, libc::IP_TOS).ok())
            .is_some_and(|v| v >> 2 == 32);
        Self::from_socket(socket, priority)
    }
}
