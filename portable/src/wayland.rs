//! winit's focus_window is a no-op on Wayland. Present the existing surface
//! with the compositor's activation token from the tray click.
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::{
    backend::{Backend, ObjectId},
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_registry, wl_surface::WlSurface},
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

pub struct Activation {
    connection: Connection,
    surface: WlSurface,
    manager: XdgActivationV1,
}

impl Activation {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = cc.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(window) = cc.window_handle().ok()?.as_raw() else {
            return None;
        };

        // SAFETY: these are winit's matching wl_display and wl_surface. The
        // tray worker is joined before the eframe root window is destroyed.
        // The guest backend does not own or disconnect the display.
        let (backend, id) = unsafe {
            (
                Backend::from_foreign_display(display.display.as_ptr().cast()),
                ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast()).ok()?,
            )
        };
        let connection = Connection::from_backend(backend);
        let surface = WlSurface::from_id(&connection, id).ok()?;
        let (globals, queue) = registry_queue_init::<Self>(&connection).ok()?;
        let manager = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
        Some(Self {
            connection,
            surface,
            manager,
        })
    }

    pub fn activate(&self, token: String) {
        self.manager.activate(token, &self.surface);
        let _ = self.connection.flush();
    }
}

impl Drop for Activation {
    fn drop(&mut self) {
        self.manager.destroy();
    }
}

// Activation has no events. Only the initial list of globals is needed.
delegate_noop!(Activation: XdgActivationV1);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Activation {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
