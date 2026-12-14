use crate::{
    player::{ICON, PAIRING_HINT},
    server::{Control, Preferences, Status},
    settings::Settings,
    tray, Result, APP_ID, TITLE,
};
use eframe::egui::{self, Button, Color32, Pos2, Rect, RichText, Stroke, Vec2};
use qrcode::{Color, QrCode};
use std::time::{Duration, Instant};

const CANVAS: Color32 = Color32::from_rgb(36, 35, 33);
const INK: Color32 = Color32::from_rgb(244, 238, 226);
const MUTED: Color32 = Color32::from_rgb(199, 189, 176);
const ACCENT: Color32 = Color32::from_rgb(245, 130, 67);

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
            let mut visuals = egui::Visuals::dark();
            cc.egui_ctx.set_theme(egui::ThemePreference::Dark);
            visuals.panel_fill = CANVAS;
            visuals.window_fill = Color32::from_rgb(52, 49, 46);
            visuals.widgets.active.bg_fill = ACCENT;
            visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(69, 65, 60);
            visuals.hyperlink_color = ACCENT;
            visuals.override_text_color = Some(INK);
            visuals.selection.bg_fill = Color32::from_rgb(120, 64, 34);
            cc.egui_ctx.set_visuals_of(egui::Theme::Dark, visuals);
            let code = link
                .as_ref()
                .ok()
                .map(|url| QrCode::new(url).expect("Pairing URL too long"));
            Ok(Box::new(Window {
                _tray: tray::show(cc, pixels),
                control,
                link,
                code,
                copied: None,
                levels: [0.; 40],
                settings: Settings::default(),
            }))
        }),
    )
}

struct Window {
    _tray: Option<tray::Tray>,
    control: Control,
    link: Result<String>,
    code: Option<QrCode>,
    copied: Option<Instant>,
    levels: [f32; 40],
    settings: Settings,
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

fn visualizer(ui: &mut egui::Ui, levels: &mut [f32; 40], target: [u8; 40]) {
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
            Color32::from_rgb(201, 104, 50).lerp_to_gamma(ACCENT, position / 0.52)
        } else {
            ACCENT.lerp_to_gamma(Color32::from_rgb(255, 179, 127), (position - 0.52) / 0.48)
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
        self.settings.show(ctx, &self.control, &state, &self.link);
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
        let title = ui.label(RichText::new(TITLE).strong().size(23.).color(INK));
        let mut header = ui.max_rect();
        header.set_top(title.rect.top());
        header.set_bottom(title.rect.bottom());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(header)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| self.settings.menu(ui, prefs, active),
        );
        ui.add_space(14.);
        ui.separator();
        ui.add_space(17.);
        let Ok(link) = &self.link else {
            ui.label(RichText::new("Pairing unavailable").size(20.).strong());
            ui.add_space(12.);
            if let Err(e) = &self.link {
                ui.label(RichText::new(e).size(15.).color(MUTED));
            }
            return;
        };
        let title = if active {
            "Streaming"
        } else if state.error.is_some() {
            "Audio paused"
        } else {
            "Ready to pair"
        };
        ui.label(RichText::new(title).size(21.).strong());
        if let Some(error) = &state.error {
            ui.label(RichText::new(error).size(14.).color(MUTED));
        }
        let detail = match state.playing.as_deref() {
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
        ui.label(RichText::new(detail).size(14.).color(MUTED));
        if let Some(tcp) = state.tcp {
            readings(ui, tcp);
        }
        if visible {
            visualizer(ui, &mut self.levels, state.levels);
        }
        if !active {
            if let Some(code) = &self.code {
                draw_code(ui, code);
            }
        }
        ui.add_space(14.);
        let hint = if active {
            "Select Stop here or in the browser."
        } else {
            PAIRING_HINT
        };
        ui.label(RichText::new(hint).size(14.).color(MUTED));
        ui.add_space(12.);
        controls(
            ui,
            prefs,
            active,
            state.priority_active,
            link,
            &mut self.copied,
            &self.control,
        );
    }
}

fn readings(ui: &mut egui::Ui, tcp: crate::transport::Snapshot) {
    let line = format!(
        "TCP {} ms  ·  Queue {} B  ·  Unsent {} B",
        tcp.rtt_ms, tcp.send_queue_bytes, tcp.unsent_bytes
    );
    let reading = ui.label(RichText::new(line).color(MUTED));
    reading.on_hover_text(format!(
        "{} unacknowledged segments, {} retransmissions",
        tcp.unacked_segments, tcp.retransmissions
    ));
}

fn controls(
    ui: &mut egui::Ui,
    prefs: &mut Preferences,
    active: bool,
    priority_active: bool,
    link: &str,
    copied: &mut Option<Instant>,
    control: &Control,
) {
    let button = |label, fill| {
        Button::new(RichText::new(label).size(14.).strong().color(CANVAS))
            .corner_radius(11.)
            .fill(fill)
            .stroke(Stroke::NONE)
    };
    if !active {
        let just_copied = copied.is_some_and(|t| t.elapsed() < Duration::from_secs(2));
        let label = if just_copied {
            "Link copied"
        } else {
            "Copy private link"
        };
        if ui.add_sized([302., 42.], button(label, ACCENT)).clicked() {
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
            if active {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized([88., 38.], button("Stop", Color32::from_rgb(217, 185, 159)))
                        .clicked()
                    {
                        control.stop(false);
                    }
                });
            }
        },
    );
    if active && prefs.priority {
        ui.small(if priority_active {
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

    #[test]
    fn desktop_menu_and_connection_help() {
        let ctx = egui::Context::default();
        let link = "http://192.168.1.42:8090/secret-token/?v=3";
        let mut window = Window {
            _tray: None,
            control: Control::new(),
            link: Ok(link.into()),
            code: Some(QrCode::new(link).unwrap()),
            copied: None,
            levels: [0.; 40],
            settings: Settings::default(),
        };
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(410., 648.));
        let mut render = |events: Vec<Event>| {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| window.draw(ctx),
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
                .collect::<std::collections::HashMap<_, _>>()
        };
        let click = |pos| {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            vec![Event::PointerMoved(pos), button(true), button(false)]
        };
        let home = render(vec![]);
        for label in ["Request Wi-Fi priority", "Copy private link", "⚙"] {
            assert!(screen.contains(home[label]), "Missing visible {label}");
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
