use crate::{
    player::{ICON, PAIRING_HINT},
    server::Control,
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
            .with_inner_size([396., 606.])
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
    let (rect, _) = ui.allocate_exact_size(Vec2::new(280., 60.), egui::Sense::hover());
    for (i, level) in levels.iter_mut().enumerate() {
        *level = (*level * 0.83).max(target[i] as f32 / 90.);
        let x = rect.left() + 3.5 + i as f32 * 7.;
        let y = rect.center().y;
        let h = *level * 26. + 0.4;
        let position = i as f32 / 39.;
        let color = if position <= 0.52 {
            Color32::from_rgb(201, 104, 50).lerp_to_gamma(ACCENT, position / 0.52)
        } else {
            ACCENT.lerp_to_gamma(Color32::from_rgb(255, 179, 127), (position - 0.52) / 0.48)
        };
        let ends = [Pos2::new(x, y - h), Pos2::new(x, y + h)];
        ui.painter().line_segment(ends, Stroke::new(3_f32, color));
        for p in ends {
            ui.painter().circle_filled(p, 1.5, color);
        }
    }
}

fn settings(ui: &mut egui::Ui) {
    ui.menu_button(RichText::new("⚙").size(21.), |ui| {
        let folder = crate::directory().filter(|dir| dir.join(crate::report::FILE).is_file());
        if ui
            .add_enabled(folder.is_some(), Button::new("Open diagnostics folder"))
            .on_disabled_hover_text("Share a playback report from your phone first.")
            .clicked()
        {
            let opener = if cfg!(windows) {
                "explorer.exe"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            if let Some(path) = folder {
                let _ = std::process::Command::new(opener).arg(path).spawn();
            }
            ui.close();
        }
        ui.separator();
        let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
        if ui.hyperlink_to(version, crate::protocol::PROJECT).clicked() {
            ui.close();
        }
    })
    .response
    .on_hover_text("Settings");
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let state = self.control.snapshot();
        let active = state.playing.is_some();
        ctx.request_repaint_after(Duration::from_millis(if active { 33 } else { 200 }));
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.);
                        let title = ui.label(RichText::new(TITLE).strong().size(23.).color(INK));
                        let mut header = ui.max_rect();
                        header.set_top(title.rect.top());
                        header.set_bottom(title.rect.bottom());
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(header)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            settings,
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
                        if let Some(error) = state.error {
                            ui.label(RichText::new(error).size(14.).color(MUTED));
                        }
                        let detail = if let Some(mode) = state.playing {
                            match mode.as_str() {
                                "rtc" => "WebRTC · 128 kbps",
                                "rtc256" => "WebRTC · 256 kbps",
                                "rtc320" => "WebRTC · 320 kbps",
                                "flac" => "Lossless · FLAC",
                                "music" => "Opus · 192 kbps",
                                "pcm24" => "24-bit PCM",
                                "pcm" => "16-bit PCM",
                                _ => "Compressed stereo",
                            }
                        } else {
                            "Connect both devices to the same network."
                        };
                        ui.label(RichText::new(detail).size(14.).color(MUTED));
                        visualizer(ui, &mut self.levels, state.levels);
                        if let Some(code) = &self.code {
                            draw_code(ui, code);
                        }
                        ui.add_space(15.);
                        let hint = if active {
                            "Use the browser to adjust playback."
                        } else {
                            PAIRING_HINT
                        };
                        ui.label(RichText::new(hint).size(14.).color(MUTED));
                        ui.add_space(14.);
                        ui.allocate_ui_with_layout(
                            Vec2::new(268., 42.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                let copied = self
                                    .copied
                                    .is_some_and(|time| time.elapsed() < Duration::from_secs(2));
                                let label = if copied {
                                    "Link copied"
                                } else {
                                    "Copy private link"
                                };
                                let button = |label, fill, fg| {
                                    Button::new(RichText::new(label).size(14.).strong().color(fg))
                                        .corner_radius(11.)
                                        .fill(fill)
                                        .stroke(Stroke::NONE)
                                };
                                let width = if active { 176. } else { 268. };
                                if ui
                                    .add_sized([width, 42.], button(label, ACCENT, CANVAS))
                                    .clicked()
                                {
                                    ctx.copy_text(link.clone());
                                    self.copied = Some(Instant::now());
                                }
                                if active {
                                    let stop =
                                        button("Stop", Color32::from_rgb(217, 185, 159), CANVAS);
                                    if ui.add_sized([84., 42.], stop).clicked() {
                                        self.control.stop(false);
                                    }
                                }
                            },
                        );
                        ui.add_space(10.);
                        #[cfg(any(windows, target_os = "macos"))]
                        ui.label(
                            RichText::new("Computer speakers stay on during playback.")
                                .size(13.)
                                .color(MUTED),
                        );
                    });
                });
        });
    }
}
