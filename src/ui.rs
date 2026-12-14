use super::*;
use gtk::cairo::{LineCap, LinearGradient};

pub fn direct_capture_option() -> gtk::CheckButton {
    gtk::CheckButton::builder()
        .label("Direct PipeWire capture")
        .active(false)
        .tooltip_text("Leave off to use PipeWire’s PulseAudio compatibility layer.")
        .build()
}

pub fn wifi_priority_option() -> gtk::CheckButton {
    gtk::CheckButton::builder()
        .label("Request Wi-Fi priority")
        .active(true)
        .tooltip_text(
            "Request high priority for WebRTC audio and CS4 for the WebSocket. Your network decides how to handle it.",
        )
        .build()
}

pub fn build(
    url: &str,
    pix: &gtk::gdk_pixbuf::Pixbuf,
    native: &gtk::CheckButton,
    priority: &gtk::CheckButton,
    state: State,
) -> Result<gtk::Window> {
    let css = gtk::CssProvider::new();
    css.load_from_data(include_bytes!("style.css"))
        .map_err(|e| e.to_string())?;
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_resizable(false);
    window.set_widget_name(APP_ID);
    gtk::StyleContext::add_provider_for_screen(
        &gtk::gdk::Screen::default().ok_or("No display")?,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let header = gtk::HeaderBar::new();
    window.set_icon(Some(&brand::icon(128)?));
    let title = gtk::Label::new(Some(TITLE));
    title.set_widget_name("wordmark");
    let attributes = gtk::pango::AttrList::new();
    attributes.insert(gtk::pango::AttrInt::new_letter_spacing(-gtk::pango::SCALE));
    title.set_attributes(Some(&attributes));
    header.set_custom_title(Some(&title));
    header.set_decoration_layout(Some("appmenu:minimize,close"));
    header.set_show_close_button(true);
    header.set_widget_name("anyspeaker-header");
    window.set_titlebar(Some(&header));
    // Installing a custom header resets the window title used by the desktop.
    window.set_title(TITLE);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 16);
    col.set_border_width(24);
    col.set_size_request(410, -1);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let status = gtk::Label::new(Some("Ready to pair"));
    status.set_widget_name("status");
    let detail = gtk::Label::new(Some("48 kHz · Stereo"));
    detail.set_widget_name("details");
    row.pack_start(&status, false, false, 0);
    row.pack_end(&detail, false, false, 0);
    col.add(&row);
    let tcp = gtk::Label::new(None);
    tcp.set_widget_name("tcp-stats");
    tcp.set_no_show_all(true);
    col.add(&tcp);
    let graph = gtk::DrawingArea::new();
    graph.set_size_request(360, 98);
    let values = Rc::new(RefCell::new([0f64; 40]));
    let show = values.clone();
    graph.connect_draw(move |area, cr| {
        let w = area.allocated_width() as f64;
        let h = area.allocated_height() as f64;
        let color = LinearGradient::new(0., 0., w, 0.);
        for (position, [r, g, b]) in [
            (0., [0xc9, 0x68, 0x32]),
            (0.52, [0xf5, 0x82, 0x43]),
            (1., [0xff, 0xb3, 0x7f]),
        ] {
            color.add_color_stop_rgb(position, r as f64 / 255., g as f64 / 255., b as f64 / 255.);
        }
        let _ = cr.set_source(&color);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_width(w / 80.);
        for (i, v) in show.borrow().iter().enumerate() {
            let x = (i as f64 + 0.5) * w / 40.;
            let y = 0.1 + v * (h - 9.) / 2.;
            cr.move_to(x, h / 2. - y);
            cr.line_to(x, h / 2. + y);
        }
        let _ = cr.stroke();
        glib::Propagation::Proceed
    });
    col.add(&graph);
    let qr = gtk::Image::from_pixbuf(Some(pix));
    qr.set_halign(gtk::Align::Center);
    qr.set_widget_name("qr");
    col.add(&qr);
    let hint = gtk::Label::new(Some("Scan the code with your phone and tap Play."));
    col.add(&hint);
    let copy = gtk::Button::with_label("Copy private link");
    copy.set_widget_name("copy-link");
    let link = url.to_string();
    copy.connect_clicked(move |button| {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&link);
        button.set_label("Link copied")
    });
    col.add(&copy);
    let folder = diagnostics::directory();
    let logs = gtk::Button::with_label("Open diagnostics folder");
    logs.set_tooltip_text(folder.to_str());
    logs.set_no_show_all(true);
    let previous_logs = folder.join("diagnostics.jsonl").is_file();
    logs.set_visible(previous_logs);
    logs.connect_clicked(move |_| {
        gio::AppInfo::launch_default_for_uri_async(
            &gio::File::for_path(&folder).uri(),
            None::<&gio::AppLaunchContext>,
            None::<&gio::Cancellable>,
            |result| {
                if let Err(e) = result {
                    eprintln!("Could not open diagnostics folder: {e}");
                }
            },
        );
    });
    col.add(&logs);
    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let stop_button = gtk::Button::with_label("Stop");
    stop_button.set_widget_name("stop-stream");
    stop_button.set_sensitive(false);
    let st = state.clone();
    stop_button.connect_clicked(move |_| stop(&st, StopReason::Desktop));
    window.connect_delete_event({
        let st = state.clone();
        move |_, _| {
            request_quit(&st);
            glib::Propagation::Stop
        }
    });
    let options = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let advanced = gtk::Expander::new(Some("Advanced capture"));
    advanced.add(native);
    advanced.set_tooltip_text(Some(
        "PulseAudio compatibility is the default on each launch.",
    ));
    options.add(&advanced);
    options.add(priority);
    let priority = priority.clone();
    foot.pack_start(&options, false, false, 0);
    stop_button.set_valign(gtk::Align::Center);
    foot.pack_end(&stop_button, false, false, 0);
    col.add(&foot);
    let native = native.clone();
    let mut last = String::new();
    let mut network_at = Instant::now();
    let minimized = Rc::new(std::cell::Cell::new(false));
    let hidden = minimized.clone();
    window.connect_window_state_event(move |_, event| {
        hidden.set(
            event
                .new_window_state()
                .contains(gtk::gdk::WindowState::ICONIFIED),
        );
        glib::Propagation::Proceed
    });
    let st = state.clone();
    let hidden = minimized.clone();
    glib::timeout_add_local(Duration::from_millis(100), move || {
        let session = st.borrow();
        if session.log.saved && !logs.is_visible() {
            logs.show();
        }
        let codec = match session.active.as_ref() {
            Some(a) if a.sender.is_none() => "stopping",
            Some(a) => a.codec.as_str(),
            None if session.warning.is_some() => "warning",
            None => "idle",
        };
        if last != codec {
            let idle = matches!(codec, "idle" | "warning");
            native.set_sensitive(idle);
            priority.set_sensitive(idle);
            stop_button.set_sensitive(!idle && codec != "stopping");
            status.set_text(match codec {
                "stopping" => "Restoring PC audio…",
                "warning" => "Check PC audio",
                "idle" => "Ready to pair",
                _ => "Streaming",
            });
            status.set_tooltip_text(session.warning.as_deref());
            detail.set_text(match codec {
                "music" => "Opus   /   192 kbps",
                "ima" => "ADPCM   /   48 kHz",
                "pcm" => "16-bit PCM   /   48 kHz",
                "pcm24" => "24-bit PCM   /   48 kHz",
                "flac" => "16-bit FLAC   /   48 kHz",
                "rtc" => "Opus   /   128 kbps",
                "rtc256" => "Opus   /   256 kbps",
                "rtc320" => "Opus   /   320 kbps",
                _ => "48 kHz · Stereo",
            });
            hint.set_text(if codec == "warning" {
                "Audio routing issue. Hover over the status for details."
            } else if codec == "stopping" {
                "Please wait while the PC output is restored."
            } else if idle && session.stopped_by_pc {
                "Tap Play on your phone or scan the code to pair."
            } else if idle {
                "Scan the code with your phone and tap Play."
            } else {
                "Stop here, on your phone or from the panel."
            });
            qr.set_visible(idle);
            copy.set_visible(idle);
            tcp.hide();
            network_at = Instant::now();
            last = codec.to_string();
        }
        if !hidden.get() && Instant::now() >= network_at {
            network_at = Instant::now() + Duration::from_millis(500);
            if let Some((s, priority)) = session
                .active
                .as_ref()
                .filter(|a| a.sender.is_some())
                .and_then(|a| a.network.latest.map(|s| (s, a.network.priority)))
            {
                tcp.set_text(&format!(
                    "TCP {} ms  ·  Queue {} B  ·  Unsent {} B",
                    s.rtt_ms, s.send_queue_bytes, s.unsent_bytes
                ));
                tcp.set_tooltip_text(Some(&format!(
                    "Smoothed TCP round trip. Queue includes unsent and unacknowledged bytes.\n{} unacknowledged segments, {} retransmissions since connection.\nWi-Fi priority marking {}.",
                    s.unacked_segments, s.retransmissions, if priority { "on" } else { "off" }
                )));
                tcp.show();
            } else {
                tcp.hide();
            }
        }
        glib::ControlFlow::Continue
    });
    let st = state.clone();
    glib::timeout_add_local(Duration::from_millis(33), move || {
        // Keep sending the phone spectrum, but skip local animation and
        // drawing entirely while the desktop window is hidden.
        if minimized.get() || !graph.is_mapped() {
            return glib::ControlFlow::Continue;
        }
        let session = st.borrow();
        let target = session.active.as_ref().map(|a| a.levels).unwrap_or([0; 40]);
        let mut changed = false;
        for (v, t) in values.borrow_mut().iter_mut().zip(target) {
            let t = f64::from(t) / 100.;
            let old = *v;
            *v += (t - *v) * if t > *v { 0.60 } else { 0.22 };
            if (*v - t).abs() < 0.001 {
                *v = t
            }
            changed |= *v != old;
        }
        if changed {
            graph.queue_draw()
        }
        glib::ControlFlow::Continue
    });
    window.add(&col);
    window.connect_destroy(move |_| request_quit(&state));
    Ok(window)
}
