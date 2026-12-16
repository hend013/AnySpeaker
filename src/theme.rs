//! Apply the desktop's appearance to the whole GTK application, including
//! popovers and dialogs. The QR pixels and launcher artwork stay unchanged.
use crate::{
    appearance::{self, Preferences},
    palette::{hex, Palette},
    session::State,
    Result,
};
use gtk::prelude::*;
use std::{cell::Cell, fmt::Write, rc::Rc};

fn native_palette(window: &gtk::Window, preferences: Preferences) -> Palette {
    let context = window.style_context();
    let named = |name| {
        context
            .lookup_color(name)
            .map(|c| [c.red(), c.green(), c.blue()].map(|v| (255. * v).round() as u8))
    };
    // Older desktops may have a GTK theme but no appearance portal.
    let dark = preferences.dark.unwrap_or_else(|| {
        window
            .settings()
            .is_some_and(|s| s.is_gtk_application_prefer_dark_theme())
            || named("theme_bg_color")
                .or_else(|| named("theme_base_color"))
                .is_some_and(|[r, g, b]| {
                    299 * r as u32 + 587 * g as u32 + 114 * (b as u32) < 128_000
                })
    });
    let accent = preferences
        .accent
        .or_else(|| named("accent_bg_color"))
        .or_else(|| named("theme_selected_bg_color"));
    Palette::new(dark, accent)
}

fn stylesheet(p: Palette) -> String {
    let mut sheet = String::new();
    for (name, colour) in [
        ("canvas", p.canvas),
        (
            "switch_rail",
            if p.dark {
                [121, 118, 114]
            } else {
                [119, 116, 109]
            },
        ),
        ("ink", p.ink),
        ("muted", p.muted),
        ("surface", p.surface),
        ("divider", p.divider),
        ("hover", p.hover),
        ("accent", p.accent),
        ("accent_hover", p.accent_hover),
        ("accent_text", p.accent_text),
        ("on_accent", p.on_accent),
        ("secondary", p.secondary),
        ("secondary_hover", p.secondary_hover),
        ("disabled", p.disabled),
        ("danger", p.danger),
        ("on_danger", p.on_danger),
        ("danger_hover", p.danger_hover),
    ] {
        writeln!(sheet, "@define-color {name} {};", hex(colour)).unwrap();
    }
    sheet.push_str(include_str!("style.css"));
    sheet
}

pub fn install(window: &gtk::Window, state: &State) -> Result<Rc<Cell<Palette>>> {
    let screen = WidgetExt::screen(window).ok_or("No display")?;
    let preferences = Rc::new(Cell::new(Preferences::default()));
    let initial = native_palette(window, preferences.get());
    let current = Rc::new(Cell::new(initial));
    let css = gtk::CssProvider::new();
    css.load_from_data(stylesheet(initial).as_bytes())
        .map_err(|e| e.to_string())?;
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    state.borrow_mut().desktop_theme = initial.into();

    let refresh = {
        let css = css.clone();
        let state = state.clone();
        let current = current.clone();
        let preferences = preferences.clone();
        move |window: &gtk::Window| {
            let palette = native_palette(window, preferences.get());
            // Loading CSS may trigger style-updated again.
            if current.replace(palette) == palette {
                return;
            }
            state.borrow_mut().desktop_theme = palette.into();
            if let Err(e) = css.load_from_data(stylesheet(palette).as_bytes()) {
                eprintln!("Could not apply desktop colours: {e}");
            }
            window.queue_draw();
        }
    };
    window.connect_style_updated(refresh.clone());
    let weak = window.downgrade();
    let watch = appearance::watch(move |prefs| {
        preferences.set(prefs);
        if let Some(window) = weak.upgrade() {
            refresh(&window);
        }
    });
    let watch = Cell::new(Some(watch));
    window.connect_destroy(move |_| {
        watch.take();
        gtk::StyleContext::remove_provider_for_screen(&screen, &css);
    });
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{palette::Rgb, ui};
    use std::{collections::HashMap, time::Duration};

    // Use a private session bus and a dummy link. This exercises the real
    // portal subscription without changing the user's desktop settings.
    #[test]
    #[ignore = "run via tests/desktop.sh with an isolated session bus"]
    fn desktop_colours() {
        assert_eq!(std::env::var("GSETTINGS_BACKEND").as_deref(), Ok("memory"));
        let runtime = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
        assert_eq!(std::env::var("XDG_RUNTIME_DIR").unwrap(), runtime);
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        const PORTAL: &str = "org.freedesktop.portal.Desktop";
        const PATH: &str = "/org/freedesktop/portal/desktop";
        const INTERFACE: &str = "org.freedesktop.portal.Settings";
        const NAMESPACE: &str = "org.freedesktop.appearance";
        let owner = bus
            .call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "RequestName",
                Some(&(PORTAL, 4u32).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
            )
            .unwrap();
        assert_eq!(owner.child_get::<u32>(0), 1);
        let node = gio::DBusNodeInfo::for_xml(
            "<node><interface name='org.freedesktop.portal.Settings'>
            <method name='ReadAll'><arg type='as' direction='in'/><arg type='a{sa{sv}}' direction='out'/></method>
            </interface></node>",
        ).unwrap();
        let slate = [111, 131, 150];
        let triple = |rgb: Rgb| {
            let [r, g, b] = rgb.map(|n| f64::from(n) / 255.);
            (r, g, b).to_variant()
        };
        let id = bus
            .register_object(PATH, &node.lookup_interface(INTERFACE).unwrap())
            .method_call(move |_, _, _, _, _, _, call| {
                let values = HashMap::from([
                    ("color-scheme", 1u32.to_variant()),
                    ("accent-color", triple(slate)),
                ]);
                call.return_value(Some(&(HashMap::from([(NAMESPACE, values)]),).to_variant()));
            })
            .build()
            .unwrap();
        gtk::init().unwrap();
        let state = State::default();
        let link = ui::PREVIEW_LINK;
        let native = ui::direct_capture_option();
        let window = ui::build(
            link,
            &ui::pairing_code(link).unwrap(),
            &native,
            &ui::wifi_priority_option(),
            state.clone(),
        )
        .unwrap();
        window.show_all();
        glib::MainContext::default().block_on(async {
            for (name, dark, accent) in [
                ("slate", true, slate),
                ("blue", true, [53, 132, 228]),
                ("purple", false, [145, 65, 172]),
                ("yellow", true, [255, 237, 32]),
            ] {
                if name != "slate" {
                    for (key, value) in [
                        ("color-scheme", (if dark { 1u32 } else { 2 }).to_variant()),
                        ("accent-color", triple(accent)),
                    ] {
                        bus.emit_signal(
                            None,
                            PATH,
                            INTERFACE,
                            "SettingChanged",
                            Some(&(NAMESPACE, key, value).to_variant()),
                        )
                        .unwrap();
                    }
                }
                let expected = Palette::new(dark, Some(accent));
                for _ in 0..100 {
                    if state.borrow().desktop_theme == expected.into() && window.is_mapped() {
                        break;
                    }
                    glib::timeout_future(Duration::from_millis(10)).await;
                }
                assert_eq!(state.borrow().desktop_theme, expected.into());
                glib::timeout_future(Duration::from_millis(220)).await;
                for (key, colour) in [
                    ("canvas", expected.canvas),
                    ("ink", expected.ink),
                    ("accent", accent),
                    ("on_accent", expected.on_accent),
                ] {
                    let c = window.style_context().lookup_color(key).unwrap();
                    assert_eq!(
                        [c.red(), c.green(), c.blue()].map(|v| (v * 255.).round() as u8),
                        colour
                    );
                }
                if let Some(folder) = std::env::var_os("ANYSPEAKER_TEST_PREVIEWS") {
                    let image = cairo::ImageSurface::create(
                        cairo::Format::ARgb32,
                        window.allocated_width(),
                        window.allocated_height(),
                    )
                    .unwrap();
                    window.draw(&cairo::Context::new(&image).unwrap());
                    let dest = std::path::Path::new(&folder).join(format!("desktop-{name}.png"));
                    image
                        .write_to_png(&mut std::fs::File::create(dest).unwrap())
                        .unwrap();
                    let popover = native
                        .ancestor(gtk::Popover::static_type())
                        .unwrap()
                        .downcast::<gtk::Popover>()
                        .unwrap();
                    popover.popup();
                    glib::timeout_future(Duration::from_millis(250)).await;
                    let menu = popover.child().unwrap();
                    let image = cairo::ImageSurface::create(
                        cairo::Format::ARgb32,
                        menu.allocated_width(),
                        menu.allocated_height(),
                    )
                    .unwrap();
                    let cr = cairo::Context::new(&image).unwrap();
                    let [r, g, b] = expected.canvas.map(|v| f64::from(v) / 255.);
                    cr.set_source_rgb(r, g, b);
                    cr.paint().unwrap();
                    menu.draw(&cr);
                    let dest = std::path::Path::new(&folder).join(format!("settings-{name}.png"));
                    image
                        .write_to_png(&mut std::fs::File::create(dest).unwrap())
                        .unwrap();
                    popover.popdown();
                }
            }
        });
        window.close();
        bus.unregister_object(id).unwrap();
    }
}
