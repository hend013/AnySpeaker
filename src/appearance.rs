//! Read-only desktop preferences, shared by GTK and the portable UI.
use gio::{
    glib::{variant::ToVariant, Variant, VariantTy},
    prelude::*,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const SCHEME: &str = "color-scheme";
const ACCENT: &str = "accent-color";

#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub struct Preferences {
    pub dark: Option<bool>,
    pub accent: Option<[u8; 3]>,
}

type Values = HashMap<String, Variant>;

fn portal_accent(value: &Variant) -> Option<[u8; 3]> {
    if !value.is::<(f64, f64, f64)>() {
        return None;
    }
    let (r, g, b) = value.get::<(f64, f64, f64)>()?;
    let rgb = [r, g, b];
    // The portal specifies sRGB in [0, 1]. An out-of-range triple means unset.
    rgb.iter()
        .all(|v| (0.0..=1.0).contains(v))
        .then(|| rgb.map(|v| (255.0 * v).round() as u8))
}

fn preferences(portal: &Values, fallback: Preferences) -> Preferences {
    Preferences {
        dark: match portal.get(SCHEME).and_then(Variant::get::<u32>) {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => fallback.dark,
        },
        accent: portal
            .get(ACCENT)
            .and_then(portal_accent)
            .or(fallback.accent),
    }
}

fn gnome_settings() -> Option<gio::Settings> {
    // GNOME schemas can be installed even when a different desktop is running.
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .ok()?;
    if !desktop.split(':').any(|d| d.eq_ignore_ascii_case("GNOME")) {
        return None;
    }
    let schema =
        gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    Some(gio::Settings::new_full(
        &schema,
        None::<&gio::SettingsBackend>,
        None,
    ))
}

// https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/enum.AccentColor.html
fn gnome_accent(name: &str) -> Option<[u8; 3]> {
    Some(match name {
        "blue" => [0x35, 0x84, 0xe4],
        "teal" => [0x21, 0x90, 0xa4],
        "green" => [0x3a, 0x94, 0x4a],
        "yellow" => [0xc8, 0x88, 0x00],
        "orange" => [0xed, 0x5b, 0x00],
        "red" => [0xe6, 0x2d, 0x42],
        "pink" => [0xd5, 0x61, 0x99],
        "purple" => [0x91, 0x41, 0xac],
        "slate" => [0x6f, 0x83, 0x96],
        _ => return None,
    })
}

fn gnome_preferences(settings: &gio::Settings) -> Preferences {
    let Some(schema) = settings.settings_schema() else {
        return Preferences::default();
    };
    let read = |key| schema.has_key(key).then(|| settings.string(key));
    Preferences {
        dark: match read(SCHEME).as_deref() {
            Some("prefer-dark") => Some(true),
            Some("prefer-light") => Some(false),
            _ => None,
        },
        accent: read(ACCENT).as_deref().and_then(gnome_accent),
    }
}

struct Observer {
    gnome: Option<gio::Settings>,
    portal: RefCell<Values>,
    previous: Cell<Option<Preferences>>,
    update: Box<dyn Fn(Preferences)>,
    cancel: gio::Cancellable,
    subscription: RefCell<Option<(gio::DBusConnection, gio::SignalSubscriptionId)>>,
}

impl Observer {
    fn new(gnome: Option<gio::Settings>, update: impl Fn(Preferences) + 'static) -> Rc<Self> {
        let observer = Rc::new(Self {
            gnome,
            portal: RefCell::default(),
            previous: Cell::default(),
            update: Box::new(update),
            cancel: gio::Cancellable::new(),
            subscription: RefCell::default(),
        });
        if let Some(settings) = &observer.gnome {
            let weak = Rc::downgrade(&observer);
            settings.connect_changed(None, move |_, key| {
                if matches!(key, SCHEME | ACCENT) {
                    if let Some(observer) = weak.upgrade() {
                        observer.refresh();
                    }
                }
            });
        }
        observer.refresh();
        observer
    }

    fn refresh(&self) {
        let fallback = self
            .gnome
            .as_ref()
            .map(gnome_preferences)
            .unwrap_or_default();
        let current = preferences(&self.portal.borrow(), fallback);
        if self.previous.replace(Some(current)) != Some(current) {
            (self.update)(current);
        }
    }

    fn changed(&self, message: &Variant) {
        if !message.is::<(String, String, Variant)>() {
            return;
        }
        if let Some((namespace, key, value)) = message.get::<(String, String, Variant)>() {
            if namespace == APPEARANCE && matches!(key.as_str(), SCHEME | ACCENT) {
                self.portal.borrow_mut().insert(key, value);
                self.refresh();
            }
        }
    }

    fn initial(&self, message: &Variant) {
        let Some((mut namespaces,)) = message.get::<(HashMap<String, Values>,)>() else {
            return;
        };
        if let Some(values) = namespaces.remove(APPEARANCE) {
            for (key, value) in values {
                if matches!(key.as_str(), SCHEME | ACCENT) {
                    // A live change may already have overtaken ReadAll.
                    self.portal.borrow_mut().entry(key).or_insert(value);
                }
            }
            self.refresh();
        }
    }

    fn subscribe(self: &Rc<Self>, bus: gio::DBusConnection) {
        let weak = Rc::downgrade(self);
        let id = bus.signal_subscribe(
            Some(PORTAL),
            Some(SETTINGS),
            Some("SettingChanged"),
            Some(PATH),
            Some(APPEARANCE),
            gio::DBusSignalFlags::NONE,
            move |_, _, _, _, _, message| {
                if let Some(observer) = weak.upgrade() {
                    observer.changed(message);
                }
            },
        );
        let weak = Rc::downgrade(self);
        bus.call(
            Some(PORTAL),
            PATH,
            SETTINGS,
            "ReadAll",
            Some(&(vec![APPEARANCE],).to_variant()),
            Some(VariantTy::new("(a{sa{sv}})").unwrap()),
            gio::DBusCallFlags::NONE,
            3000,
            Some(&self.cancel),
            move |result| {
                if let (Some(observer), Ok(message)) = (weak.upgrade(), result) {
                    observer.initial(&message);
                }
            },
        );
        self.subscription.replace(Some((bus, id)));
    }
}

#[must_use = "keep the watch alive to receive desktop appearance changes"]
pub struct Watch(Rc<Observer>);

impl Drop for Watch {
    fn drop(&mut self) {
        self.0.cancel.cancel();
        if let Some((bus, id)) = self.0.subscription.take() {
            bus.signal_unsubscribe(id);
        }
    }
}

/// Notify once immediately, then on changes on the caller's GLib main context.
pub fn watch(update: impl Fn(Preferences) + 'static) -> Watch {
    let observer = Observer::new(gnome_settings(), update);
    let weak = Rc::downgrade(&observer);
    gio::bus_get(
        gio::BusType::Session,
        Some(&observer.cancel),
        move |result| {
            if let (Some(observer), Ok(bus)) = (weak.upgrade(), result) {
                observer.subscribe(bus);
            }
        },
    );
    Watch(observer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gio::glib;

    #[test]
    fn portal_settings_fall_back_independently() {
        let fallback = Preferences {
            dark: Some(false),
            accent: gnome_accent("purple"),
        };
        let mut values = Values::from([(SCHEME.into(), 1_u32.to_variant())]);
        assert_eq!(preferences(&values, fallback).accent, Some([145, 65, 172]));
        for invalid in [-1.0, 1.01, f64::NAN] {
            values.insert(ACCENT.into(), (0.0, invalid, 1.0).to_variant());
            assert_eq!(preferences(&values, fallback).accent, fallback.accent);
        }
        values.insert(ACCENT.into(), (0.0, 0.5, 1.0).to_variant());
        for unknown in [0_u32, 3] {
            values.insert(SCHEME.into(), unknown.to_variant());
            assert_eq!(preferences(&values, fallback).dark, Some(false));
            assert_eq!(preferences(&values, Preferences::default()).dark, None);
            assert_eq!(preferences(&values, fallback).accent, Some([0, 128, 255]));
        }
        assert_eq!(gnome_accent("unknown"), None);
    }

    #[test]
    fn live_change_wins_over_initial_read() {
        let updates = Rc::new(RefCell::new(Vec::new()));
        let output = updates.clone();
        let observer = Observer::new(None, move |p| output.borrow_mut().push(p));
        let changed = (APPEARANCE, SCHEME, 2_u32.to_variant()).to_variant();
        observer.changed(&changed);
        observer.changed(&changed);
        let snapshot = Values::from([
            (SCHEME.into(), 1_u32.to_variant()),
            (ACCENT.into(), (0.0, 1.0, 0.5).to_variant()),
        ]);
        observer.initial(&(HashMap::from([(APPEARANCE, snapshot)]),).to_variant());
        observer.changed(&("other", SCHEME, 1_u32.to_variant()).to_variant());
        assert_eq!(updates.borrow().len(), 3);
        assert_eq!(updates.borrow()[0], Preferences::default());
        assert_eq!(
            updates.borrow()[2],
            Preferences {
                dark: Some(false),
                accent: Some([0, 255, 128]),
            }
        );
        observer.changed(&(APPEARANCE, SCHEME, 1_u32.to_variant()).to_variant());
        assert_eq!(updates.borrow()[3].dark, Some(true));
        observer.changed(&(APPEARANCE, SCHEME, 0_u32.to_variant()).to_variant());
        assert_eq!(updates.borrow()[4].dark, None);
    }

    #[test]
    fn gnome_changes_using_memory_only() {
        let Some(schema) = gio::SettingsSchemaSource::default()
            .and_then(|source| source.lookup("org.gnome.desktop.interface", true))
        else {
            return;
        };
        if !schema.has_key(SCHEME) || !schema.has_key(ACCENT) {
            return;
        }
        let backend = gio::memory_settings_backend_new();
        let settings = gio::Settings::new_full(&schema, Some(&backend), None);
        let observer = Observer::new(Some(settings.clone()), |_| {});
        settings.set_string(SCHEME, "prefer-dark").unwrap();
        settings.set_string(ACCENT, "teal").unwrap();
        assert_eq!(
            observer.previous.get().unwrap(),
            Preferences {
                dark: Some(true),
                accent: Some([33, 144, 164]),
            }
        );
        settings.set_string(SCHEME, "prefer-light").unwrap();
        assert_eq!(observer.previous.get().unwrap().dark, Some(false));
    }

    #[test]
    #[ignore = "requires a running XDG desktop portal with appearance settings"]
    fn live_desktop_portal() {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                let watch = watch(|p| println!("Desktop appearance {p:?}"));
                context.block_on(async {
                    for _ in 0..70 {
                        if !watch.0.portal.borrow().is_empty() {
                            return;
                        }
                        glib::timeout_future(std::time::Duration::from_millis(50)).await;
                    }
                    panic!("Did not receive appearance settings from the portal");
                });
            })
            .unwrap();
    }
}
