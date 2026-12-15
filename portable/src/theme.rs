//! Translate the shared desktop palette to egui, including menus and dialogs.
use crate::{
    appearance::Preferences,
    palette::{Palette, Rgb},
};
use eframe::egui::{self, Button, Color32, RichText, Stroke};

pub fn rgb([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub struct Theme {
    preferences: Preferences,
    scheme: egui::Theme,
    pub colors: Palette,
}

impl Theme {
    pub fn new(ctx: &egui::Context, preferences: Preferences) -> Self {
        // Some desktops report their default light mode as "no preference".
        // Use the window system first when the portal has no explicit scheme.
        ctx.options_mut(|options| {
            options.fallback_theme = egui::Theme::Light;
            options.theme_preference = match preferences.dark {
                Some(dark) => egui::Theme::from_dark_mode(dark).into(),
                None => egui::ThemePreference::System,
            };
        });
        let scheme = ctx.theme();
        let colors = Palette::new(scheme == egui::Theme::Dark, preferences.accent);
        ctx.set_visuals_of(scheme, visuals(scheme, &colors));
        Self {
            preferences,
            scheme,
            colors,
        }
    }

    pub fn update(&mut self, ctx: &egui::Context, preferences: Preferences) {
        if self.preferences != preferences || self.scheme != ctx.theme() {
            *self = Self::new(ctx, preferences);
        }
    }
}

fn visuals(scheme: egui::Theme, p: &Palette) -> egui::Visuals {
    let mut visuals = scheme.default_visuals();
    visuals.panel_fill = rgb(p.canvas);
    visuals.window_fill = rgb(p.surface);
    visuals.window_stroke.color = rgb(p.divider);
    visuals.faint_bg_color = rgb(p.surface);
    visuals.code_bg_color = rgb(p.canvas);
    visuals.weak_text_color = Some(rgb(p.muted));
    visuals.hyperlink_color = rgb(p.accent_text);
    visuals.selection.bg_fill = rgb(p.accent);
    visuals.selection.stroke.color = rgb(p.on_accent);
    let w = &mut visuals.widgets;
    for (widget, fill, stroke, text) in [
        (&mut w.noninteractive, p.surface, p.divider, p.ink),
        (&mut w.inactive, p.secondary, p.disabled, p.ink),
        (&mut w.hovered, p.secondary_hover, p.accent_text, p.ink),
        (&mut w.open, p.hover, p.accent_text, p.ink),
        (&mut w.active, p.accent, p.accent_text, p.on_accent),
    ] {
        widget.bg_fill = rgb(fill);
        widget.weak_bg_fill = rgb(fill);
        widget.bg_stroke.color = rgb(stroke);
        widget.fg_stroke.color = rgb(text);
    }
    visuals
}

pub fn action(
    ui: &mut egui::Ui,
    label: &str,
    size: [f32; 2],
    [fill, hover, ink]: [Rgb; 3],
) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = rgb(fill);
        widgets.hovered.weak_bg_fill = rgb(hover);
        widgets.active.weak_bg_fill = rgb(hover);
        ui.add_sized(
            size,
            Button::new(RichText::new(label).size(14.).strong().color(rgb(ink)))
                .corner_radius(11.)
                .stroke(Stroke::NONE),
        )
    })
    .inner
}
