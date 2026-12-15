//! Desktop colours. Keep the chosen accent intact on filled controls. Adjust
//! its lighter and darker variants separately for text and the visualiser.
pub type Rgb = [u8; 3];
pub const DEFAULT_ACCENT: Rgb = [245, 130, 67];
const BLACK: Rgb = [0; 3];
const WHITE: Rgb = [255; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub canvas: Rgb,
    pub ink: Rgb,
    pub muted: Rgb,
    pub surface: Rgb,
    pub hover: Rgb,
    pub divider: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    pub accent_text: Rgb,
    pub secondary: Rgb,
    pub wave: [Rgb; 3],
    pub disabled: Rgb,
    pub danger: Rgb,
    pub on_danger: Rgb,
    pub danger_hover: Rgb,
    pub accent_hover: Rgb,
    pub secondary_hover: Rgb,
}

pub fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn mix(base: Rgb, target: Rgb, percent: u32) -> Rgb {
    std::array::from_fn(|i| {
        ((base[i] as u32 * (100 - percent) + target[i] as u32 * percent + 50) / 100) as u8
    })
}

fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|channel| {
        let v = f64::from(channel) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let a = luminance(a) + 0.05;
    let b = luminance(b) + 0.05;
    a.max(b) / a.min(b)
}

fn readable(foreground: Rgb, background: Rgb, ink: Rgb, minimum: f64) -> Rgb {
    (0..100)
        .step_by(2)
        .map(|amount| mix(foreground, ink, amount))
        .find(|&colour| contrast(colour, background) >= minimum)
        .unwrap_or(ink)
}

// Keep the same foreground when the pointer moves over the button.
fn filled(background: Rgb) -> (Rgb, Rgb) {
    if contrast(background, WHITE) >= contrast(background, BLACK) {
        (WHITE, mix(background, BLACK, 12))
    } else {
        (BLACK, mix(background, WHITE, 14))
    }
}

impl Palette {
    pub fn new(dark: bool, accent: Option<Rgb>) -> Self {
        let (canvas, ink, muted, surface, hover, danger) = if dark {
            (
                [36, 35, 33],
                [244, 238, 226],
                [199, 196, 191],
                [52, 51, 50],
                [70, 69, 67],
                [255, 165, 151],
            )
        } else {
            (
                [250, 249, 246],
                [37, 36, 34],
                [94, 92, 88],
                [237, 236, 233],
                [222, 221, 218],
                [165, 39, 31],
            )
        };
        let accent = accent.unwrap_or(DEFAULT_ACCENT);
        let (on_accent, accent_hover) = filled(accent);
        let (on_danger, danger_hover) = filled(danger);
        let wave = [mix(accent, BLACK, 18), accent, mix(accent, WHITE, 28)]
            .map(|colour| readable(colour, canvas, ink, 3.));
        Self {
            dark,
            canvas,
            ink,
            muted,
            surface,
            hover,
            accent,
            on_accent,
            accent_hover,
            danger,
            on_danger,
            danger_hover,
            wave,
            divider: mix(canvas, ink, 19),
            disabled: mix(surface, ink, 56),
            accent_text: readable(accent, hover, ink, 4.5),
            secondary: mix(surface, accent, 18),
            secondary_hover: mix(surface, accent, 26),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_in_both_schemes_even_at_extreme_accents() {
        for dark in [false, true] {
            for r in (0..=255).step_by(17) {
                for g in (0..=255).step_by(17) {
                    for b in (0..=255).step_by(17) {
                        let p = Palette::new(dark, Some([r, g, b]));
                        assert_eq!(p.accent, [r, g, b]);
                        for fill in [p.accent, p.accent_hover] {
                            assert!(contrast(p.on_accent, fill) >= 4.5);
                        }
                        for fill in [p.canvas, p.surface, p.hover] {
                            assert!(contrast(p.accent_text, fill) >= 4.5);
                            assert!(contrast(p.muted, fill) >= 4.5);
                            assert!(contrast(p.danger, fill) >= 4.5);
                        }
                        for fill in [p.secondary, p.secondary_hover] {
                            assert!(contrast(p.ink, fill) >= 4.5);
                        }
                        assert!(p.wave.iter().all(|&c| contrast(c, p.canvas) >= 3.));
                        assert!(contrast(p.danger, p.on_danger) >= 4.5);
                    }
                }
            }
        }
        assert_eq!(hex(Palette::new(true, None).accent), "#f58243");
        assert_eq!(hex([0, 3, 12]), "#00030c");
    }
}
