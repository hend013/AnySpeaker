//! One StatusNotifierItem per running Linux app, independent of playback.
//! GNOME's top bar button watches the same session bus name as the tray.
use crate::protocol::{APP_ID, TITLE};
use gio::glib::{
    self,
    variant::{ObjectPath, ToVariant},
};
use std::sync::Mutex;

pub const NAME: &str = "org.anyspeaker.Window";
pub const SIZE: i32 = 32;
pub const ITEM: &str = "org.kde.StatusNotifierItem";
pub const PATH: &str = "/StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const XML: &str = r#"<node>
  <interface name="org.kde.StatusNotifierItem">
    <method name="ProvideXdgActivationToken"><arg type="s" direction="in"/></method>
    <method name="Activate"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
  </interface>
</node>"#;

pub struct Indicator {
    cleanup: Option<Box<dyn FnOnce()>>,
}

// Match the .desktop filename, StartupWMClass and installed icon name.
pub fn desktop_id() -> &'static str {
    if crate::is_flatpak() {
        crate::FLATPAK_ID
    } else if std::env::var_os("APPIMAGE").is_some() {
        "io.github.hend013.AnySpeaker.AppImage"
    } else {
        APP_ID
    }
}

fn register(bus: &gio::DBusConnection) {
    bus.call(
        Some(WATCHER),
        "/StatusNotifierWatcher",
        WATCHER,
        "RegisterStatusNotifierItem",
        Some(&(NAME,).to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        2000,
        gio::Cancellable::NONE,
        |result| {
            if let Err(e) = result {
                eprintln!("Could not register the {TITLE} tray icon: {e}");
            }
        },
    );
}

impl Indicator {
    pub fn new(
        mut rgba: Vec<u8>,
        activate: impl Fn(Option<String>) + Send + Sync + 'static,
    ) -> Result<Self, glib::Error> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        let node = gio::DBusNodeInfo::for_xml(XML)?;
        let info = node.lookup_interface(ITEM).expect("StatusNotifierItem XML");
        // The D-Bus pixmap uses big-endian ARGB.
        for px in rgba.as_chunks_mut::<4>().0 {
            px.rotate_right(1);
        }
        let pixels = vec![(SIZE, SIZE, rgba)].to_variant();
        let icon = desktop_id();
        // Plasma and launcher clicks can supply a single-use token before Activate.
        let token = Mutex::new(None);
        let object = bus.register_object(
            PATH,
            &info,
            move |_, _, _, _, method, args, invocation| {
                match method {
                    "ProvideXdgActivationToken" => *token.lock().unwrap() = Some(args.child_get(0)),
                    "Activate" => {
                        let token = token.lock().unwrap().take();
                        activate(token);
                    }
                    _ => unreachable!(),
                }
                invocation.return_value(None);
            },
            move |_, _, _, _, property| match property {
                "Category" => "ApplicationStatus".to_variant(),
                "Id" => APP_ID.to_variant(),
                "Title" => TITLE.to_variant(),
                "Status" => "Active".to_variant(),
                "WindowId" => 0i32.to_variant(),
                "IconName" => icon.to_variant(),
                "IconPixmap" => pixels.clone(),
                "ToolTip" => (
                    icon,
                    Vec::<(i32, i32, Vec<u8>)>::new(),
                    TITLE,
                    "Show AnySpeaker",
                )
                    .to_variant(),
                "ItemIsMenu" => false.to_variant(),
                "Menu" => ObjectPath::try_from("/NO_DBUSMENU").unwrap().to_variant(),
                _ => unreachable!(),
            },
            |_, _, _, _, _, _| false,
        )?;
        let owner = gio::bus_own_name_on_connection(
            &bus,
            NAME,
            gio::BusNameOwnerFlags::DO_NOT_QUEUE,
            |_, _| {},
            |_, _| eprintln!("{TITLE} indicator name unavailable"),
        );
        // GNOME uses its own panel button. Avoid a duplicate if the user
        // also has an AppIndicator extension installed.
        let gnome = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
            .any(|d| d == "GNOME");
        let watcher = (!gnome).then(|| {
            // Register on startup and again if Plasma restarts.
            gio::bus_watch_name_on_connection(
                &bus,
                WATCHER,
                gio::BusNameWatcherFlags::NONE,
                |bus, _, _| register(&bus),
                |_, _| {},
            )
        });
        let cleanup = move || {
            if let Some(id) = watcher {
                gio::bus_unwatch_name(id);
            }
            gio::bus_unown_name(owner);
            let _ = bus.unregister_object(object);
        };
        Ok(Self {
            cleanup: Some(Box::new(cleanup)),
        })
    }
}

impl Drop for Indicator {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}
