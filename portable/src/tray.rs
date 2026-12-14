//! Keep the icon alive with the root window, even if pairing is unavailable.
use eframe::egui::{self, ViewportCommand, ViewportId};
use eframe::icon_data::IconDataExt;

#[cfg(target_os = "linux")]
use crate::indicator::SIZE;
#[cfg(any(windows, target_os = "macos"))]
const SIZE: i32 = 32;

pub fn pixels(icon: &egui::IconData) -> Vec<u8> {
    image::imageops::resize(
        &icon.to_image().expect("Invalid icon"),
        SIZE as u32,
        SIZE as u32,
        image::imageops::FilterType::Lanczos3,
    )
    .into_raw()
}

fn focus(ctx: &egui::Context) {
    // A focus request alone is ignored for a minimized window.
    for command in [
        ViewportCommand::Minimized(false),
        ViewportCommand::Visible(true),
        ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd_to(ViewportId::ROOT, command);
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub type Tray = tray_icon::TrayIcon;

#[cfg(any(windows, target_os = "macos"))]
pub fn show(cc: &eframe::CreationContext<'_>, pixels: Vec<u8>) -> Option<Tray> {
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    // The app creator runs on the native event loop, as required by AppKit.
    let ctx = cc.egui_ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            focus(&ctx);
        }
    }));
    let icon = Icon::from_rgba(pixels, SIZE as u32, SIZE as u32)
        .map_err(|e| eprintln!("Tray icon unavailable: {e}"))
        .ok()?;
    TrayIconBuilder::new()
        .with_icon(icon)
        .with_menu_on_left_click(false)
        .with_tooltip(crate::TITLE)
        .build()
        .map_err(|e| eprintln!("Tray icon unavailable: {e}"))
        .ok()
}

#[cfg(target_os = "linux")]
pub use linux::{show, Tray};

#[cfg(target_os = "linux")]
mod linux {
    use super::focus;
    use crate::indicator::Indicator;
    use gio::glib;
    use std::{sync::Arc, thread};
    use tokio::sync::oneshot;

    pub struct Tray {
        close: Option<oneshot::Sender<()>>,
        worker: Option<thread::JoinHandle<()>>,
    }

    pub fn show(cc: &eframe::CreationContext<'_>, pixels: Vec<u8>) -> Option<Tray> {
        let ctx = cc.egui_ctx.clone();
        let wayland = crate::wayland::Activation::new(cc).map(Arc::new);
        let (close, closed) = oneshot::channel();
        // Keep D-Bus responsive even when the compositor suspends redraws.
        let worker = thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                // GIO may retain a callback after unregister_object. Keep
                // ownership of the borrowed surface on this thread only.
                let surface = wayland.as_ref().map(Arc::downgrade);
                let main_context = glib::MainContext::new();
                let run = || {
                    let _icon = Indicator::new(pixels, move |token| {
                        if let (Some(activation), Some(token)) =
                            (surface.as_ref().and_then(|s| s.upgrade()), token)
                        {
                            activation.activate(token);
                        }
                        focus(&ctx);
                    })?;
                    let _ = main_context.block_on(closed);
                    Ok::<_, glib::Error>(())
                };
                if let Err(e) = main_context.with_thread_default(run).unwrap() {
                    eprintln!("Tray icon unavailable: {e}");
                }
            })
            .map_err(|e| eprintln!("Tray thread unavailable: {e}"))
            .ok()?;
        Some(Tray {
            close: Some(close),
            worker: Some(worker),
        })
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            // Release the borrowed Wayland surface before eframe drops the window.
            self.close.take();
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_restore(ctx: &egui::Context) {
        let out = ctx.run(Default::default(), |_| {});
        assert!(matches!(
            out.viewport_output[&ViewportId::ROOT].commands.as_slice(),
            [
                ViewportCommand::Minimized(false),
                ViewportCommand::Visible(true),
                ViewportCommand::Focus
            ]
        ));
    }

    #[test]
    fn click_restores_then_focuses_the_root_window() {
        let ctx = egui::Context::default();
        focus(&ctx);
        assert_restore(&ctx);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "run with bash tests/desktop.sh --portable on an isolated session bus"]
    fn linux_activation() {
        use crate::indicator::{ITEM, NAME, PATH};
        use gio::glib::variant::ToVariant;
        use std::time::{Duration, Instant};

        std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let registered = || {
            bus.call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                Some(&(NAME,).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                2000,
                gio::Cancellable::NONE,
            )
            .unwrap()
            .child_get::<bool>(0)
        };
        assert!(!registered());
        let cc = eframe::CreationContext::_new_kittest(egui::Context::default());
        let icon = eframe::icon_data::from_png_bytes(crate::player::ICON).unwrap();
        let tray = show(&cc, pixels(&icon)).unwrap();
        let start = Instant::now();
        while !registered() {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..2 {
            bus.call_sync(
                Some(NAME),
                PATH,
                ITEM,
                "Activate",
                Some(&(0i32, 0i32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                2000,
                gio::Cancellable::NONE,
            )
            .unwrap();
            assert_restore(&cc.egui_ctx);
        }
        drop(tray);
        assert!(!registered());
    }
}
