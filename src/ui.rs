use crate::{
    brand, indicator,
    player::PAIRING_HINT,
    protocol::{APP_ID, TITLE},
    session::{request_quit, stop, State, StopReason},
    Result,
};
use gtk::cairo::{LineCap, LinearGradient};
use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gtk::prelude::*;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn pairing_code(url: &str) -> Result<Pixbuf> {
    let code = qrcode::QrCode::new(url).map_err(|e| e.to_string())?;
    // Keep a four-module white margin and scale by whole pixels so that GTK
    // never blurs neighbouring squares. No helper needs the private URL.
    let width = code.width() + 8;
    let mut pixels = vec![255; width * width * 3];
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == qrcode::Color::Dark {
                let start = ((y + 4) * width + x + 4) * 3;
                pixels[start..start + 3].fill(0);
            }
        }
    }
    let size = width as i32;
    Pixbuf::from_mut_slice(pixels, Colorspace::Rgb, false, 8, size, size, size * 3)
        .scale_simple(size * 4, size * 4, InterpType::Nearest)
        .ok_or("Could not render the pairing code.".into())
}

pub fn direct_capture_option() -> gtk::CheckButton {
    let flatpak = crate::is_flatpak();
    gtk::CheckButton::builder()
        .label("Direct PipeWire capture")
        .active(false)
        .sensitive(!flatpak)
        .tooltip_text(if flatpak {
            "Flatpak connects through the PulseAudio socket."
        } else {
            "Leave off to use PulseAudio or PipeWire’s PulseAudio compatibility layer."
        })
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

pub fn indicator(window: &gtk::Window) -> Result<indicator::Indicator> {
    // GIO dispatches calls on the main context that registered the object.
    let window = glib::SendWeakRef::from(window.downgrade());
    let pixels = brand::icon(indicator::SIZE)?.read_pixel_bytes().to_vec();
    indicator::Indicator::new(pixels, move |token| {
        if let Some(window) = window.upgrade() {
            if let Some(token) = token {
                window.set_startup_id(&token);
            }
            window.deiconify();
            window.present();
        }
    })
    .map_err(|e| e.to_string())
}

pub fn build(
    url: &str,
    pix: &gtk::gdk_pixbuf::Pixbuf,
    native: &gtk::CheckButton,
    priority: &gtk::CheckButton,
    state: State,
) -> Result<gtk::Window> {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_resizable(false);
    window.set_widget_name(APP_ID);
    let theme = crate::theme::install(&window, &state)?;
    let header = gtk::HeaderBar::new();
    window.set_icon(Some(&brand::icon(128)?));
    let title = gtk::Label::new(Some(TITLE));
    title.set_widget_name("wordmark");
    let attributes = gtk::pango::AttrList::new();
    attributes.insert(gtk::pango::AttrInt::new_letter_spacing(-gtk::pango::SCALE));
    title.set_attributes(Some(&attributes));
    let heading = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    heading.set_direction(gtk::TextDirection::Ltr);
    let logo = brand::transparent_logo(theme.clone(), 30)?;
    logo.set_widget_name("header-logo");
    heading.add(&logo);
    heading.add(&title);
    header.set_custom_title(Some(&heading));
    let notice = gtk::Label::new(None);
    notice.set_no_show_all(true);
    notice.set_line_wrap(true);
    notice.set_max_width_chars(40);
    notice.set_justify(gtk::Justification::Center);
    let shortcuts_icon = brand::transparent_logo(theme.clone(), 16)?;
    let (settings, logs, setup) = crate::settings::button(
        &window,
        native,
        state.clone(),
        url,
        &notice,
        &shortcuts_icon,
    );
    header.pack_end(&settings);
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
        for (position, [r, g, b]) in [0., 0.52, 1.].into_iter().zip(theme.get().wave) {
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
    let mut mixer = crate::volume::Mixer::new(&state.borrow().master);
    col.add(&mixer.widget);
    let qr = gtk::Image::from_pixbuf(Some(pix));
    qr.set_halign(gtk::Align::Center);
    qr.set_widget_name("qr");
    col.add(&qr);
    let hint = gtk::Label::new(Some(PAIRING_HINT));
    hint.set_justify(gtk::Justification::Center);
    col.add(&hint);
    let copy = gtk::Button::with_label("Copy private link");
    copy.set_widget_name("copy-link");
    let link = url.to_string();
    copy.connect_clicked(move |button| {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).set_text(&link);
        button.set_label("Link copied")
    });
    let pairing = gtk::Box::new(gtk::Orientation::Vertical, 8);
    pairing.add(&notice);
    pairing.add(&copy);
    col.add(&pairing);
    let warning = gtk::Button::new();
    warning.set_widget_name("firewall-warning");
    warning.set_no_show_all(true);
    warning.connect_clicked(move |_| setup.emit_clicked());
    col.add(&warning);
    let address = crate::connection::address(url);
    let mut previous_failure = None;
    let mut checked_at = None::<Instant>;
    let add_device = gtk::ToggleButton::with_label("Add device");
    add_device.set_widget_name("add-device");
    add_device.set_no_show_all(true);
    col.add(&add_device);
    let foot = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let stop_button = gtk::Button::with_label("Stop");
    stop_button.set_widget_name("stop-stream");
    stop_button.set_no_show_all(true);
    let st = state.clone();
    stop_button.connect_clicked(move |_| stop(&st, StopReason::Desktop));
    window.connect_delete_event({
        let st = state.clone();
        move |_, _| {
            request_quit(&st);
            glib::Propagation::Stop
        }
    });
    foot.pack_start(priority, false, false, 0);
    let priority = priority.clone();
    stop_button.set_valign(gtk::Align::Center);
    foot.pack_end(&stop_button, false, false, 0);
    col.add(&foot);
    let native = native.clone();
    let direct_available = !crate::is_flatpak();
    let mut last = (String::new(), 0, (0, 0, false));
    let stats = tcp.clone();
    let toggle = add_device.clone();
    let mut update_controls = move |st: &State, paired: usize, streaming: usize| {
        let session = st.borrow();
        if session.diagnostics_saved() && !logs.is_sensitive() {
            logs.set_sensitive(true);
        }
        let codec = session.status();
        let active = session.active_count();
        if paired != last.1 {
            // Put the private QR code away once a new page has connected.
            add_device.set_active(false);
            copy.set_label("Copy private link");
        }
        let reveal = paired == 0 || add_device.is_active();
        let failure = session.udp_warning();
        if failure != previous_failure {
            previous_failure = failure;
            warning.set_visible(failure.is_some());
            if let Some((number, peer)) = failure {
                warning.set_label("WebRTC timed out · Check UDP 8090…");
                if let Some(address) = address
                    .filter(|_| checked_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)))
                {
                    checked_at = Some(Instant::now());
                    let warning = warning.downgrade();
                    let state = Rc::downgrade(st);
                    glib::MainContext::default().spawn_local(async move {
                        if matches!(
                            gio::spawn_blocking(move || crate::firewall::blocked(address, peer))
                                .await,
                            Ok(true)
                        ) {
                            if let (Some(button), Some(state)) =
                                (warning.upgrade(), state.upgrade())
                            {
                                if state.borrow().udp_warning() == Some((number, peer)) {
                                    button.set_label("UFW blocked UDP 8090 · Review access…");
                                }
                            }
                        }
                    });
                }
            }
        }
        mixer.update(st, !reveal);
        let summary = (streaming, active, reveal);
        if last.0 != codec || last.1 != paired || last.2 != summary {
            let idle = matches!(codec, "idle" | "warning");
            native.set_sensitive(idle && direct_available);
            priority.set_sensitive(idle);
            stop_button.set_visible(active > 0);
            stop_button.set_label(if active > 1 { "Stop all" } else { "Stop" });
            status.set_text(match codec {
                "connecting" => "Connecting…",
                "stopping" => "Restoring PC audio…",
                "warning" => "Check PC audio",
                "idle" if paired == 0 => "Ready to pair",
                "idle" => "Paired",
                _ => "Streaming",
            });
            status.set_tooltip_text(session.warning.as_deref());
            detail.set_text(match codec {
                _ if streaming > 1 => "48 kHz · Stereo",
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
            mixer
                .counts
                .set_text(&format!("{paired} paired  ·  {streaming} streaming"));
            hint.set_visible(reveal || idle || codec == "stopping");
            hint.set_text(if codec == "warning" {
                "Audio routing issue. Hover over the status for details."
            } else if codec == "stopping" {
                "Please wait while the PC output is restored."
            } else if reveal {
                PAIRING_HINT
            } else {
                "Tap Play on a paired device to listen."
            });
            qr.set_visible(reveal);
            pairing.set_visible(reveal);
            copy.set_visible(reveal);
            add_device.set_visible(paired > 0 && paired < crate::protocol::MAX_DEVICES);
            add_device.set_label(if reveal { "Hide QR code" } else { "Add device" });
            stats.hide();
            last = (codec.to_owned(), paired, summary);
            return true;
        }
        false
    };
    let mut network_at = Instant::now();
    // Coalesce a burst of session or window changes into one GTK update.
    // A channel wake is safe even while the session is mutably borrowed.
    let (tx, mut updates) = tokio::sync::mpsc::channel(1);
    let wake = Rc::new(move || {
        let _ = tx.try_send(());
    });
    state.borrow_mut().wake = Some(wake.clone());
    let changed = wake.clone();
    toggle.connect_toggled(move |_| changed());
    let changed = wake.clone();
    graph.connect_map(move |_| changed());
    let changed = wake.clone();
    graph.connect_unmap(move |_| changed());
    let minimized = Rc::new(std::cell::Cell::new(false));
    let hidden = minimized.clone();
    window.connect_window_state_event(move |_, event| {
        hidden.set(
            event
                .new_window_state()
                .contains(gtk::gdk::WindowState::ICONIFIED),
        );
        wake();
        glib::Propagation::Proceed
    });
    let mut master = state.borrow().master.changes().clone();
    let st = state.clone();
    let view = glib::MainContext::default().spawn_local(async move {
        let mut animating = false;
        let mut next_frame = Instant::now();
        loop {
            let refresh = tokio::select! {
                event = updates.recv() => if event.is_none() { break; } else { true },
                volume = master.changed() => if volume.is_err() { break; } else { true },
                _ = glib::timeout_future(next_frame.saturating_duration_since(Instant::now())), if animating => false,
            };
            let session = st.borrow();
            let (paired, streaming) = session.counts();
            if refresh && update_controls(&st, paired, streaming) {
                network_at = Instant::now();
            }
            // Hidden windows and a settled idle waveform have no animation
            // source. Mapping the graph or starting playback wakes us again.
            if minimized.get() || !graph.is_mapped() {
                animating = false;
                continue;
            }
            let now = Instant::now();
            if refresh && animating && now < next_frame {
                continue;
            }
            let low_power = session.low_power.load(std::sync::atomic::Ordering::Relaxed);
            next_frame = now + Duration::from_millis(if low_power { 125 } else { 33 });
            if streaming > 0 && now >= network_at {
                network_at = now + Duration::from_millis(if low_power { 1000 } else { 500 });
                if let Some((s, priority)) = session.tcp() {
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
            let target = session.levels();
            let mut changed = false;
            // A low-power frame covers roughly four normal frames. Preserve
            // the visualiser's rise and decay times at the slower cadence.
            let steps = if low_power { 4 } else { 1 };
            let rise = 0.40_f64.powi(steps);
            let decay = 0.78_f64.powi(steps);
            for (v, t) in values.borrow_mut().iter_mut().zip(target) {
                let t = f64::from(t) / 100.;
                let old = *v;
                *v = t + (old - t) * if t > old { rise } else { decay };
                if (*v - t).abs() < 0.001 {
                    *v = t
                }
                changed |= *v != old;
            }
            if changed {
                graph.queue_draw()
            }
            animating = streaming > 0 || changed;
        }
    });
    window.add(&col);
    window.connect_destroy(move |_| {
        view.abort();
        request_quit(&state);
    });
    Ok(window)
}

#[test]
fn pairing_code_preserves_the_qr_grid_and_quiet_zone() {
    let local = std::net::SocketAddr::from(([192, 168, 100, 100], crate::protocol::PORT));
    let (_, url) = crate::connection::pairing_link(local, "/00000000-0000-4000-8000-000000000000/");
    let expected = "http://192.168.100.100:8090/00000000-0000-4000-8000-000000000000/?v=3";
    let code = qrcode::QrCode::new(expected).unwrap();
    let image = pairing_code(&url).unwrap();
    let pixels = image.read_pixel_bytes();
    let side = (code.width() + 8) * 4;
    assert_eq!(image.width() as usize, side);
    assert_eq!(image.height() as usize, side);
    let grid = 4..4 + code.width();
    for y in 0..side {
        for x in 0..side {
            let (i, j) = (x / 4, y / 4);
            let dark = grid.contains(&i)
                && grid.contains(&j)
                && code[(i - 4, j - 4)] == qrcode::Color::Dark;
            let start = y * image.rowstride() as usize + x * 3;
            assert_eq!(&pixels[start..start + 3], &[if dark { 0 } else { 255 }; 3]);
        }
    }
}
