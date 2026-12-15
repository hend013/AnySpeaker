#[cfg(test)]
use crate::mixer::Level;
use crate::{
    palette::Palette,
    player::{HEADER_DARK, HEADER_LIGHT, ICON, PAIRING_HINT},
    server::{Control, Device, Preferences, Status},
    settings::Settings,
    theme::{action, rgb, Theme},
    tray, Result, APP_ID, TITLE,
};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};
use qrcode::{Color, QrCode};
use std::time::{Duration, Instant};

pub fn run(control: Control, link: Result<String>) -> eframe::Result<()> {
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("Invalid icon");
    let pixels = tray::pixels(&icon);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id(if crate::is_flatpak() {
                crate::FLATPAK_ID
            } else {
                APP_ID
            })
            .with_inner_size([410., 648.])
            .with_min_inner_size([355., 520.])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            let code = link
                .as_ref()
                .ok()
                .map(|url| QrCode::new(url).expect("Pairing URL too long"));
            Ok(Box::new(Window {
                _tray: tray::show(cc, pixels, control.clone()),
                theme: Theme::new(&cc.egui_ctx, control.appearance()),
                header: Header::new(&cc.egui_ctx),
                control,
                link,
                code,
                copied: None,
                adding_at: None,
                levels: [0.; 40],
                settings: Settings::default(),
            }))
        }),
    )
}

struct Window {
    _tray: Option<tray::Tray>,
    theme: Theme,
    header: Header,
    control: Control,
    link: Result<String>,
    code: Option<QrCode>,
    copied: Option<Instant>,
    adding_at: Option<usize>,
    levels: [f32; 40],
    settings: Settings,
}

struct Header {
    light: egui::TextureHandle,
    dark: egui::TextureHandle,
}

impl Header {
    fn new(ctx: &egui::Context) -> Self {
        let load = |name: &str, bytes: &[u8]| {
            let png = eframe::icon_data::from_png_bytes(bytes).expect("Invalid header logo");
            let size = [png.width as usize, png.height as usize];
            let logo = egui::ColorImage::from_rgba_unmultiplied(size, &png.rgba);
            ctx.load_texture(name, logo, egui::TextureOptions::LINEAR)
        };
        Self {
            light: load("header-light", HEADER_LIGHT),
            dark: load("header-dark", HEADER_DARK),
        }
    }

    fn show(&self, ui: &mut egui::Ui, ink: Color32) -> Rect {
        const SIDE: f32 = 32.;
        const GAP: f32 = 7.;
        let logo = if ui.visuals().dark_mode {
            &self.dark
        } else {
            &self.light
        };
        let title = egui::WidgetText::from(RichText::new(TITLE).strong().size(23.).color(ink))
            .into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body);
        let size = Vec2::new(SIDE + GAP + title.size().x, SIDE.max(title.size().y));
        ui.allocate_ui_with_layout(
            size,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.image((logo.id(), Vec2::splat(SIDE)));
                ui.label(title);
            },
        )
        .response
        .rect
    }
}

fn draw_code(ui: &mut egui::Ui, code: &QrCode) {
    let modules = code.width() + 8;
    let dpi = ui.ctx().pixels_per_point();
    let step = (240. * dpi / modules as f32).floor() / dpi;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::splat(modules as f32 * step), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 14., Color32::WHITE);
    let origin = (rect.min.to_vec2() * dpi).round() / dpi;
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == Color::Dark {
                let p = origin + Vec2::new((4 + x) as f32, (4 + y) as f32) * step;
                painter.rect_filled(
                    Rect::from_min_size(p.to_pos2(), Vec2::splat(step)),
                    0.,
                    Color32::BLACK,
                );
            }
        }
    }
}

fn visualizer(ui: &mut egui::Ui, levels: &mut [f32; 40], target: [u8; 40], palette: &Palette) {
    let [low, mid, high] = palette.wave.map(rgb);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().min(350.), 84.),
        egui::Sense::hover(),
    );
    for (i, level) in levels.iter_mut().enumerate() {
        let goal = target[i] as f32 / 90.;
        *level += (goal - *level) * if goal > *level { 0.60 } else { 0.22 };
        let x = rect.left() + (0.5 + i as f32) * rect.width() / 40.;
        let y = rect.center().y;
        let h = *level * 37. + 0.4;
        let position = i as f32 / 39.;
        let color = if position <= 0.52 {
            low.lerp_to_gamma(mid, position / 0.52)
        } else {
            mid.lerp_to_gamma(high, (position - 0.52) / 0.48)
        };
        let ends = [Pos2::new(x, y - h), Pos2::new(x, y + h)];
        ui.painter().line_segment(ends, Stroke::new(4_f32, color));
        for p in ends {
            ui.painter().circle_filled(p, 2., color);
        }
    }
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.draw(ctx)
    }
}

impl Window {
    fn draw(&mut self, ctx: &egui::Context) {
        self.theme.update(ctx, self.control.appearance());
        let state = self.control.snapshot();
        let active = state.playing.is_some();
        let mut prefs = state.preferences;
        let visible = !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        ctx.request_repaint_after(Duration::from_millis(if active && visible {
            33
        } else {
            200
        }));
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        self.desktop(ui, &state, &mut prefs, visible);
                    });
                });
        });
        if prefs != state.preferences {
            self.control.configure(prefs);
        }
        self.settings
            .show(ctx, &self.control, &state, &self.link, &self.theme.colors);
    }

    fn desktop(
        &mut self,
        ui: &mut egui::Ui,
        state: &Status,
        prefs: &mut Preferences,
        visible: bool,
    ) {
        let active = state.playing.is_some();
        ui.add_space(16.);
        let title = self.header.show(ui, rgb(self.theme.colors.ink));
        let mut header = ui.max_rect();
        header.set_top(title.top());
        header.set_bottom(title.bottom());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| self.settings.menu(ui, prefs, active, &self.control),
        );
        ui.add_space(14.);
        ui.separator();
        ui.add_space(17.);
        let Ok(link) = &self.link else {
            ui.label(RichText::new("Pairing unavailable").size(20.).strong());
            ui.add_space(12.);
            if let Err(e) = &self.link {
                ui.label(RichText::new(e).size(15.).weak());
            }
            return;
        };
        let title = if state.streaming > 0 {
            "Streaming"
        } else if state.connecting > 0 {
            "Connecting…"
        } else if active {
            "Restoring PC audio…"
        } else if state.error.is_some() {
            "Check PC audio"
        } else if state.paired > 0 {
            "Paired"
        } else {
            "Ready to pair"
        };
        ui.label(RichText::new(title).size(21.).strong());
        if let Some(error) = &state.error {
            ui.label(RichText::new(error).size(14.).weak());
        }
        let detail = match state.playing.as_deref() {
            _ if state.streaming != 1 => "48 kHz · Stereo",
            Some("rtc") => "WebRTC · 128 kbps",
            Some("rtc256") => "WebRTC · 256 kbps",
            Some("rtc320") => "WebRTC · 320 kbps",
            Some("flac") => "16-bit FLAC · 48 kHz",
            Some("music") => "Opus · 192 kbps",
            Some("pcm24") => "24-bit PCM · 48 kHz",
            Some("pcm") => "16-bit PCM · 48 kHz",
            Some(_) => "ADPCM · 48 kHz",
            None => "48 kHz · Stereo",
        };
        if state.paired > 0 {
            let counts = format!("{} paired · {} streaming", state.paired, state.streaming);
            ui.label(RichText::new(counts).size(14.).weak());
        }
        ui.label(RichText::new(detail).size(14.).weak());
        if state.streaming == 1 {
            if let Some(tcp) = state.tcp {
                readings(ui, tcp);
            }
        }
        if visible {
            visualizer(ui, &mut self.levels, state.levels, &self.theme.colors);
        }
        if self.adding_at != Some(state.paired) {
            self.adding_at = None;
        }
        if state.paired > 0 && state.paired < crate::protocol::MAX_DEVICES {
            let label = if self.adding_at.is_some() {
                "Hide QR code"
            } else {
                "Add device"
            };
            if ui.button(label).clicked() {
                self.adding_at = self.adding_at.is_none().then_some(state.paired);
            }
            ui.add_space(8.);
        }
        let show_qr = state.paired == 0 || self.adding_at.is_some();
        if show_qr {
            if let Some(code) = &self.code {
                draw_code(ui, code);
            }
        }
        ui.add_space(14.);
        let hint = if state.connecting > 0 && state.streaming == 0 {
            "Waiting for the device to connect."
        } else if active && state.streaming == 0 {
            "Please wait while the PC output is restored."
        } else if show_qr {
            PAIRING_HINT
        } else if state.streaming > 1 {
            "Stop all ends every stream. Stop Stream in a browser ends only that stream."
        } else if state.streaming == 1 {
            "Select Stop here or Stop Stream in the browser."
        } else {
            "Tap Play on a paired device to listen."
        };
        ui.label(RichText::new(hint).size(14.).weak());
        ui.add_space(12.);
        controls(
            ui,
            prefs,
            state,
            show_qr.then_some(link.as_str()),
            &mut self.copied,
            &self.control,
            &self.theme.colors,
        );
        if let Some(number) = mixer(ui, state) {
            self.control.disconnect(number);
        }
    }
}

fn mixer(ui: &mut egui::Ui, state: &Status) -> Option<u64> {
    let mut disconnect = None;
    ui.add_space(8.);
    ui.allocate_ui_with_layout(
        Vec2::new(302., 0.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.separator();
            volume_row(ui, "Master volume", state.master.get(), |v| {
                state.master.set(v)
            });
            if !state.devices.is_empty() {
                ui.add_space(6.);
                ui.strong("Connected devices");
                egui::ScrollArea::vertical()
                    .id_salt("device-volumes")
                    .min_scrolled_height(165.)
                    .max_height(165.)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for device in &state.devices {
                            ui.push_id(device.number, |ui| {
                                if device_row(ui, device).clicked() {
                                    disconnect = Some(device.number);
                                }
                            });
                        }
                    });
            }
        },
    );
    disconnect
}

fn device_row(ui: &mut egui::Ui, device: &Device) -> egui::Response {
    ui.separator();
    volume_row(ui, &device.label, device.level.get(), |v| {
        device.level.set(v)
    });
    let status = if device.streaming {
        "Streaming"
    } else {
        "Paired"
    };
    ui.horizontal(|ui| {
        ui.small(format!("#{} · {status} · {}", device.number, device.remote));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.button("Disconnect")
                .on_hover_text(format!("Disconnect {} (#{})", device.label, device.number))
        })
        .inner
    })
    .inner
}

fn volume_row(ui: &mut egui::Ui, name: &str, percent: u8, edit: impl FnOnce(u8)) {
    ui.horizontal(|ui| {
        let title = ui
            .allocate_ui_with_layout(
                Vec2::new(124., 20.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
                        .id
                },
            )
            .inner;
        let mut value = percent.min(100);
        ui.spacing_mut().slider_width = 115.;
        let slider = egui::Slider::new(&mut value, 0..=100)
            .show_value(false)
            .trailing_fill(true);
        // Only write on a user edit. Painting an idle row must not override a
        // browser update or mark its initial level as already configured.
        if ui.add(slider).labelled_by(title).changed() {
            edit(value);
        }
        ui.monospace(format!("{percent}%"));
    });
}

fn readings(ui: &mut egui::Ui, tcp: crate::transport::Snapshot) {
    let line = format!(
        "TCP {} ms  ·  Queue {} B  ·  Unsent {} B",
        tcp.rtt_ms, tcp.send_queue_bytes, tcp.unsent_bytes
    );
    let reading = ui.label(RichText::new(line).weak());
    reading.on_hover_text(format!(
        "{} unacknowledged segments, {} retransmissions",
        tcp.unacked_segments, tcp.retransmissions
    ));
}

fn controls(
    ui: &mut egui::Ui,
    prefs: &mut Preferences,
    state: &Status,
    link: Option<&str>,
    copied: &mut Option<Instant>,
    control: &Control,
    p: &Palette,
) {
    let active = state.playing.is_some();
    if let Some(link) = link {
        let just_copied = copied.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        let label = if just_copied {
            "Link copied"
        } else {
            "Copy private link"
        };
        if action(
            ui,
            label,
            [302., 42.],
            [p.accent, p.accent_hover, p.on_accent],
        )
        .clicked()
        {
            ui.ctx().copy_text(link.to_owned());
            *copied = Some(Instant::now());
        }
        ui.add_space(10.);
    }
    ui.allocate_ui_with_layout(
        Vec2::new(302., 38.),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_enabled(
                !active,
                egui::Checkbox::new(&mut prefs.priority, "Request Wi-Fi priority"),
            )
            .on_hover_text(
                "Request high priority for this stream. Your network decides how to handle it.",
            )
            .on_disabled_hover_text("Stop playback to change priority.");
            let listeners = state.streaming + state.connecting;
            if listeners > 0 {
                let label = if listeners > 1 { "Stop all" } else { "Stop" };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if action(
                        ui,
                        label,
                        [88., 38.],
                        [p.secondary, p.secondary_hover, p.ink],
                    )
                    .clicked()
                    {
                        control.stop(false);
                    }
                });
            }
        },
    );
    if active && prefs.priority {
        ui.small(if state.priority_active {
            "Wi-Fi priority requested"
        } else {
            "Wi-Fi priority unavailable"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{epaint::Shape, Event, PointerButton, RawInput};

    fn window(ctx: &egui::Context) -> Window {
        let link = "http://192.168.1.42:8090/secret-token/?v=3";
        Window {
            _tray: None,
            theme: Theme::new(ctx, Default::default()),
            header: Header::new(ctx),
            control: Control::new(),
            link: Ok(link.into()),
            code: Some(QrCode::new(link).unwrap()),
            copied: None,
            adding_at: None,
            levels: [0.; 40],
            settings: Settings::default(),
        }
    }

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(410., 648.))
    }

    fn draw(
        ctx: &egui::Context,
        events: Vec<Event>,
        ui: impl FnMut(&egui::Context),
    ) -> std::collections::HashMap<String, Pos2> {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(screen()),
                events,
                ..Default::default()
            },
            ui,
        );
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                Shape::Text(t) => Some((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect().center(),
                )),
                _ => None,
            })
            .collect()
    }

    fn click(pos: Pos2) -> Vec<Event> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        vec![Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn live_appearance_updates_the_window_controls_and_wave_but_keeps_qr_contrast() {
        let ctx = egui::Context::default();
        let mut window = window(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Light);
        for (system_dark, dark, accent) in [
            (true, Some(false), Some([0, 16, 96])),
            (false, Some(true), Some([225, 250, 255])),
            (false, None, None),
            (true, None, None),
        ] {
            window
                .control
                .set_appearance(crate::appearance::Preferences { dark, accent });
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(screen()),
                    system_theme: Some(egui::Theme::from_dark_mode(system_dark)),
                    ..Default::default()
                },
                |ctx| window.draw(ctx),
            );
            let p = Palette::new(dark.unwrap_or(system_dark), accent);
            let visuals = &ctx.style().visuals;
            let logo = if dark.unwrap_or(system_dark) {
                window.header.dark.id()
            } else {
                window.header.light.id()
            };
            let mut mark = None;
            let mut title = None;
            for shape in &output.shapes {
                match &shape.shape {
                    image if image.texture_id() == logo => {
                        mark = Some(image.visual_bounding_rect())
                    }
                    Shape::Text(text) if text.galley.text() == TITLE => {
                        title = Some(Rect::from_min_size(text.pos, text.galley.size()));
                    }
                    _ => {}
                }
            }
            let mark = mark.expect("Missing header logo for this theme");
            let title = title.expect("Missing wordmark");
            assert_eq!(mark.size(), Vec2::splat(32.));
            assert!((title.left() - mark.right() - 7.).abs() <= 1.);
            assert!((title.center().y - mark.center().y).abs() <= 1.);
            assert!((mark.union(title).center().x - screen().center().x).abs() <= 1.);
            assert_eq!(visuals.panel_fill, rgb(p.canvas));
            assert_eq!(visuals.window_fill, rgb(p.surface));
            assert_eq!(visuals.hyperlink_color, rgb(p.accent_text));
            for color in [rgb(p.accent), Color32::WHITE, Color32::BLACK] {
                assert!(output
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, Shape::Rect(rect) if rect.fill == color)));
            }
            assert!(output.shapes.iter().any(
                |s| matches!(&s.shape, Shape::Circle(circle) if circle.fill == rgb(p.wave[0]))
            ));
        }
    }

    #[test]
    fn add_device_reveals_the_link_until_another_page_pairs() {
        let ctx = egui::Context::default();
        let mut window = window(&ctx);
        let mut state = window.control.snapshot();
        state.paired = 1;
        let mut render = |state: &Status, events| {
            draw(&ctx, events, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.vertical_centered(|ui| {
                        let mut prefs = state.preferences;
                        window.desktop(ui, state, &mut prefs, true);
                    });
                });
            })
        };
        let idle = render(&state, vec![]);
        assert!(idle.contains_key("1 paired · 0 streaming"));
        assert!(!idle.contains_key("Copy private link"));
        state.playing = Some("rtc".into());
        state.connecting = 1;
        let connecting = render(&state, vec![]);
        assert!(connecting.contains_key("Connecting…"));
        assert!(connecting.contains_key("Stop"));
        assert!(connecting.contains_key("1 paired · 0 streaming"));
        state.connecting = 0;
        state.playing = Some("pcm".into());
        state.streaming = 1;
        let live = render(&state, vec![]);
        assert!(live.contains_key("Stop"));
        render(&state, click(live["Add device"]));
        let adding = render(&state, vec![]);
        assert!(adding.contains_key("Hide QR code"));
        assert!(adding.contains_key("Copy private link"));
        state.paired = 2;
        state.streaming = 2;
        let joined = render(&state, vec![]);
        assert!(joined.contains_key("2 paired · 2 streaming"));
        assert!(!joined.contains_key("Copy private link"));
        assert!(joined.contains_key("Stop all"));
        state.paired = crate::protocol::MAX_DEVICES;
        assert!(!render(&state, vec![]).contains_key("Add device"));
    }

    #[test]
    fn mixer_distinguishes_matching_names_and_retains_personal_levels() {
        let ctx = egui::Context::default();
        let mut state = Control::new().snapshot();
        for number in [3, 7] {
            state.devices.push(crate::server::Device {
                number,
                label: "Kitchen".into(),
                remote: [192, 168, 101, 120].into(),
                streaming: number == 3,
                level: Level::default(),
            });
        }
        let clicked = std::cell::Cell::new(None);
        let render = |events| {
            draw(&ctx, events, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.vertical_centered(|ui| clicked.set(mixer(ui, &state)));
                });
            })
        };
        let labels = render(vec![]);
        for label in [
            "Master volume",
            "Connected devices",
            "Kitchen",
            "#3 · Streaming · 192.168.101.120",
            "#7 · Paired · 192.168.101.120",
            "Disconnect",
        ] {
            assert!(
                labels.contains_key(label),
                "Missing {label} from {labels:?}"
            );
        }
        state.devices[1].level.set(35);
        let labels = render(vec![]);
        assert!(labels.contains_key("35%"));
        // Click in the track immediately to the left of the second percentage.
        let mut press = click(labels["35%"] - Vec2::new(78., 0.));
        let release = press.pop().unwrap();
        render(press);
        render(vec![release]);
        assert_ne!(state.devices[1].level.get(), 35);
        assert_eq!(state.devices[0].level.get(), 100);
        assert_eq!(state.master.get(), 100);
        // The duplicate button text in the map refers to the last row.
        render(click(labels["Disconnect"]));
        assert_eq!(clicked.get(), Some(7));
    }

    #[test]
    fn desktop_menu_and_connection_help() {
        let ctx = egui::Context::default();
        let mut window = window(&ctx);
        let mut render = |events| draw(&ctx, events, |ctx| window.draw(ctx));
        let home = render(vec![]);
        for label in [
            "Request Wi-Fi priority",
            "Copy private link",
            "Master volume",
            "⚙",
        ] {
            assert!(screen().contains(home[label]), "Missing visible {label}");
        }
        render(click(home["Request Wi-Fi priority"]));
        render(click(home["⚙"]));
        render(vec![]);
        let menu = render(vec![]);
        for label in [
            "Advanced capture",
            "Connection help…",
            "Open diagnostics folder",
            "Check for updates…",
            "Uninstall AnySpeaker…",
        ] {
            assert!(menu.contains_key(label), "{label} missing from {menu:?}");
        }
        render(click(menu["Connection help…"]));
        render(vec![]);
        let help = render(vec![]);
        assert!(
            help.contains_key("Listening on 192.168.1.42:8090"),
            "{help:?}"
        );
        assert!(!help.keys().any(|line| line.contains("secret-token")));
        assert!(!window.control.snapshot().preferences.priority);
    }
}
