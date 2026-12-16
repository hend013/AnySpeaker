//! Native, keyboard-accessible list of paired devices.
use crate::session::{stop, Device, State, StopReason};
use gtk::prelude::*;

pub struct DeviceList {
    pub widget: gtk::Box,
    pub counts: gtk::Label,
    devices: gtk::Box,
    rows: Vec<(u64, Row)>,
    revision: Option<u64>,
}

struct Row {
    widget: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    disconnect: gtk::Button,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.style_context().add_class(class);
    label.set_xalign(0.);
    label
}

impl Row {
    fn new(device: &Device, state: &State) -> Self {
        let number = device.number;
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        widget.style_context().add_class("device-row");
        let icon = crate::ui::symbol("phone-symbolic", 22);
        icon.style_context().add_class("device-icon");
        widget.add(&icon);
        let info = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = label("", "device-title");
        let detail = label("", "device-detail");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        info.add(&title);
        info.add(&detail);
        widget.pack_start(&info, true, true, 0);

        let disconnect = gtk::Button::with_label("Disconnect");
        disconnect.set_widget_name(&format!("disconnect-device-{number}"));
        disconnect.style_context().add_class("disconnect");
        disconnect.set_valign(gtk::Align::Center);
        let state = state.clone();
        disconnect.connect_clicked(move |_| stop(&state, StopReason::RemoveDevice(number)));
        widget.add(&disconnect);
        Self {
            widget,
            title,
            detail,
            disconnect,
        }
    }

    fn update_description(&self, device: &Device) {
        let status = if device.playing {
            "Streaming"
        } else {
            "Paired"
        };
        let mut description = if device.named {
            format!("Device {} · {status}", device.number)
        } else {
            status.to_owned()
        };
        if let Some(ip) = device.remote {
            description.push_str(&format!(" · {ip}"));
        }
        if self.title.text() != device.label || self.detail.text() != description {
            let name = &device.label;
            self.title.set_text(name);
            self.detail.set_text(&description);
            self.title.set_tooltip_text(Some(name));
            self.detail.set_tooltip_text(Some(&description));
            let target = format!("{name}, {description}");
            if let Some(accessible) = self.disconnect.accessible() {
                accessible.set_name(&format!("Disconnect {target}"));
            }
            self.disconnect.set_tooltip_text(Some(&format!(
                "Disconnect {name} from this PC. Tap Reconnect and Resume on the device to pair again."
            )));
        }
    }
}

impl DeviceList {
    pub fn new() -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 4);
        widget.set_widget_name("connected-devices");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        header.add(&label("Connected devices", "device-heading"));
        let counts = label("", "device-detail");
        header.pack_end(&counts, false, false, 0);
        widget.add(&header);
        let devices = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.add(&devices);
        widget.show_all();
        widget.hide();
        widget.set_no_show_all(true);
        Self {
            widget,
            counts,
            devices,
            rows: Vec::new(),
            revision: None,
        }
    }

    pub fn update(&mut self, state: &State, visible: bool) {
        self.widget.set_visible(visible);
        let session = state.borrow();
        if self.revision != Some(session.device_revision) {
            self.sync_rows(state, session.devices());
            self.revision = Some(session.device_revision);
        }
    }

    fn sync_rows(&mut self, state: &State, devices: Vec<Device>) {
        // Only remove departed pages. Stable row identities preserve keyboard
        // focus as other listeners arrive, rename or leave.
        self.rows.retain(|(number, row)| {
            let keep = devices.iter().any(|d| d.number == *number);
            if !keep {
                self.devices.remove(&row.widget);
            }
            keep
        });
        for device in devices {
            if let Some((_, row)) = self.rows.iter().find(|(n, _)| *n == device.number) {
                row.update_description(&device);
            } else {
                let row = Row::new(&device, state);
                row.update_description(&device);
                self.devices.add(&row.widget);
                row.widget.show_all();
                self.rows.push((device.number, row));
            }
        }
    }
}
