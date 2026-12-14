// One service for the lifetime of a stream. Plasma discovers it through its
// watcher, and our GNOME panel button watches the same name directly.
use super::{Socket, State};
use crate::protocol::{APP_ID, TITLE};
use glib::variant::{ObjectPath, ToVariant};
use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub const NAME: &str = "org.anyspeaker.Stream";
pub const ITEM: &str = "org.kde.StatusNotifierItem";
pub const PATH: &str = "/StatusNotifierItem";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const XML: &str = r#"<node>
  <interface name="org.kde.StatusNotifierItem">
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
    stop: Arc<AtomicBool>,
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
    fn new(bus: gio::DBusConnection) -> Result<Self, glib::Error> {
        let node = gio::DBusNodeInfo::for_xml(XML)?;
        let info = node.lookup_interface(ITEM).expect("StatusNotifierItem XML");
        let stop = Arc::new(AtomicBool::new(false));
        let clicked = stop.clone();
        let pixels = crate::brand::icon(32)
            .map(|icon| {
                // GTK supplies RGBA. The D-Bus pixmap uses big-endian ARGB.
                let mut data = icon.read_pixel_bytes().to_vec();
                for px in data.as_chunks_mut::<4>().0 {
                    px.rotate_right(1);
                }
                vec![(32i32, 32i32, data)]
            })
            .unwrap_or_default()
            .to_variant();
        let object = bus.register_object(
            PATH,
            &info,
            move |_, _, _, _, method, _, invocation| {
                if method == "Activate" {
                    clicked.store(true, Ordering::Relaxed);
                }
                invocation.return_value(None);
            },
            move |_, _, _, _, property| match property {
                "Category" => "ApplicationStatus".to_variant(),
                "Id" => APP_ID.to_variant(),
                "Title" => format!("{TITLE} · Streaming").to_variant(),
                "Status" => "Active".to_variant(),
                "WindowId" => 0i32.to_variant(),
                "IconName" => APP_ID.to_variant(),
                "IconPixmap" => pixels.clone(),
                "ToolTip" => (
                    APP_ID,
                    Vec::<(i32, i32, Vec<u8>)>::new(),
                    TITLE,
                    "Streaming · Click to stop",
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
            // Register on startup and again if Plasma restarts mid-stream.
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
            stop,
        })
    }

    pub fn stop_requested(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl Drop for Indicator {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

pub fn show(state: &State, socket: &Socket) {
    let weak = Rc::downgrade(state);
    let socket = socket.clone();
    gio::bus_get(
        gio::BusType::Session,
        gio::Cancellable::NONE,
        move |result| {
            let Some(state) = weak.upgrade() else { return };
            let mut session = state.borrow_mut();
            let Some(active) = session
                .active
                .as_mut()
                .filter(|a| a.ws == socket && a.sender.is_some())
            else {
                return;
            };
            match result.and_then(Indicator::new) {
                Ok(indicator) => active.indicator = Some(indicator),
                Err(e) => eprintln!("Desktop indicator unavailable: {e}"),
            }
        },
    );
}
