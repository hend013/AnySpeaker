//! Native, keyboard-accessible controls for the outgoing streams.
use crate::{
    mixer::Level,
    route::Master,
    session::{stop, Device, State, StopReason},
};
use gtk::prelude::*;
use std::{cell::Cell, rc::Rc};

pub struct Mixer {
    pub widget: gtk::Box,
    pub counts: gtk::Label,
    master: Slider,
    devices: gtk::Box,
    rows: Vec<(u64, Row)>,
    revision: Option<u64>,
}

struct Row {
    widget: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    slider: Slider,
    level: Level,
    disconnect: gtk::Button,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.style_context().add_class(class);
    label.set_xalign(0.);
    label
}

struct Slider {
    scale: gtk::Scale,
    percent: gtk::Label,
    displayed: Rc<Cell<u8>>,
    handler: glib::SignalHandlerId,
}

impl Slider {
    fn new(id: &str, row: &gtk::Box, value: u8, edit: impl Fn(u8) + 'static) -> Self {
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., 100., 1.);
        scale.set_widget_name(id);
        scale.set_draw_value(false);
        scale.set_round_digits(0);
        scale.set_increments(1., 5.);
        scale.set_value(f64::from(value.min(100)));
        let percent = label(&format!("{value}%"), "volume-percent");
        percent.set_width_chars(5);
        percent.set_xalign(1.);
        row.pack_start(&scale, true, true, 0);
        row.add(&percent);
        let text = percent.clone();
        let displayed = Rc::new(Cell::new(value));
        let local = displayed.clone();
        let handler = scale.connect_value_changed(move |scale| {
            let value = scale.value().round() as u8;
            local.set(value);
            edit(value);
            text.set_text(&format!("{value}%"));
        });
        Self {
            scale,
            percent,
            displayed,
            handler,
        }
    }

    fn update(&self, value: u8) {
        if self.displayed.replace(value) == value {
            return;
        }
        // Display system amplification but never send a clamped echo to the PC.
        let position = f64::from(value.min(100));
        if self.scale.value() != position {
            self.scale.block_signal(&self.handler);
            self.scale.set_value(position);
            self.scale.unblock_signal(&self.handler);
        }
        self.percent.set_text(&format!("{value}%"));
    }
}

impl Row {
    fn new(device: &Device, state: &State) -> Self {
        let number = device.number;
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let info = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = label("", "volume-title");
        let detail = label("", "volume-detail");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        info.add(&title);
        info.add(&detail);
        header.pack_start(&info, true, true, 0);

        let disconnect = gtk::Button::with_label("Disconnect");
        disconnect.set_widget_name(&format!("disconnect-device-{number}"));
        disconnect.style_context().add_class("disconnect");
        disconnect.set_valign(gtk::Align::Center);
        let state = state.clone();
        disconnect.connect_clicked(move |_| stop(&state, StopReason::RemoveDevice(number)));
        header.add(&disconnect);
        widget.add(&header);

        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let level = device.level.clone();
        let slider = Slider::new(
            &format!("device-volume-{number}"),
            &controls,
            level.get(),
            move |value| level.set(value),
        );
        widget.add(&controls);
        Self {
            widget,
            title,
            detail,
            slider,
            level: device.level.clone(),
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
            if let Some(accessible) = self.slider.scale.accessible() {
                accessible.set_name(&format!("Volume for {target}"));
            }
            if let Some(accessible) = self.disconnect.accessible() {
                accessible.set_name(&format!("Disconnect {target}"));
            }
            self.disconnect.set_tooltip_text(Some(&format!(
                "Disconnect {name} from this PC. Select Play on the device to pair again."
            )));
        }
    }
}

impl Mixer {
    pub fn new(master: &Master) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 10);
        widget.set_widget_name("mixer");
        let main = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        main.add(&label("Master volume", "volume-title"));
        let level = master.clone();
        let master = Slider::new("master-volume", &main, master.get(), move |value| {
            level.set(value)
        });
        master.scale.set_tooltip_text(Some(
            "Adjust the volume for all listeners. When streaming one app, other apps keep their PC volume.",
        ));
        if let Some(accessible) = master.scale.accessible() {
            accessible.set_name("Master volume for all listeners");
        }
        widget.add(&main);
        widget.add(&gtk::Separator::new(gtk::Orientation::Horizontal));

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        header.add(&label("Connected devices", "volume-title"));
        let counts = label("", "volume-detail");
        header.pack_end(&counts, false, false, 0);
        widget.add(&header);
        let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_propagate_natural_height(true);
        scroll.set_max_content_height(180);
        let devices = gtk::Box::new(gtk::Orientation::Vertical, 10);
        scroll.add(&devices);
        widget.add(&scroll);
        widget.show_all();
        widget.hide();
        widget.set_no_show_all(true);
        Self {
            widget,
            counts,
            master,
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
        if !visible {
            return;
        }
        self.master.update(session.master.get());
        for (_, row) in &self.rows {
            row.slider.update(row.level.get());
        }
    }

    fn sync_rows(&mut self, state: &State, devices: Vec<Device>) {
        // Only remove departed pages. Stable row identities preserve keyboard
        // focus and active drags as other listeners arrive, rename or leave.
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
