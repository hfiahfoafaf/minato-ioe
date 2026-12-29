use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use genio_domain::ThemeMode;

const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
const NOTO_SANS_MONO_REGULAR: &[u8] =
    include_bytes!("../../../assets/fonts/NotoSansMono-Regular.ttf");

/// Builds egui font definitions with bundled Noto Sans and Noto Sans Mono
/// so full Vietnamese diacritics and geometric UI symbols render cleanly
/// on Linux Mint, other Linux distros, and Windows without system font drift.
pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto_sans".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_REGULAR)),
    );
    fonts.font_data.insert(
        "noto_sans_mono".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_MONO_REGULAR)),
    );

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "noto_sans_mono".to_owned());
    proportional.insert(0, "noto_sans".to_owned());

    let monospace = fonts.families.entry(FontFamily::Monospace).or_default();
    monospace.insert(0, "noto_sans".to_owned());
    monospace.insert(0, "noto_sans_mono".to_owned());

    fonts
}

/// Installs bundled Vietnamese-capable fonts into the egui context once at startup.
pub fn configure_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_font_definitions());
}

/// Semantic design tokens for Minato IOE ("Obsidian Mint" dark / "Porcelain Mint" light).
#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub is_dark: bool,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub surface_1: Color32,
    pub surface_2: Color32,
    pub surface_3: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub accent_primary: Color32,
    pub accent_secondary: Color32,
    pub accent_on_primary: Color32,
    pub status_success: Color32,
    pub status_warning: Color32,
    pub status_danger: Color32,
    pub modal_scrim: Color32,
}

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 14.0;
pub const SPACE_LG: f32 = 18.0;
#[allow(dead_code)]
pub const SPACE_XL: f32 = 24.0;

pub const RADIUS_CONTROL: u8 = 9;
pub const RADIUS_CARD: u8 = 14;
pub const RADIUS_MODAL: u8 = 16;
pub const RADIUS_PILL: u8 = 255;

pub fn tokens_for(mode: ThemeMode, system_dark: bool) -> ThemeTokens {
    let dark = match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => system_dark,
    };

    if dark {
        // Dark theme — "Obsidian Mint"
        ThemeTokens {
            is_dark: true,
            bg_canvas: Color32::from_rgb(0x09, 0x0D, 0x12),
            bg_sidebar: Color32::from_rgb(0x0D, 0x13, 0x1B),
            surface_1: Color32::from_rgb(0x11, 0x19, 0x23),
            surface_2: Color32::from_rgb(0x17, 0x22, 0x30),
            surface_3: Color32::from_rgb(0x1E, 0x2C, 0x3E),
            border_subtle: Color32::from_rgb(0x24, 0x34, 0x47),
            border_strong: Color32::from_rgb(0x32, 0x47, 0x60),
            text_primary: Color32::from_rgb(0xF1, 0xF5, 0xFA),
            text_secondary: Color32::from_rgb(0x9E, 0xB0, 0xC6),
            text_disabled: Color32::from_rgb(0x62, 0x74, 0x8A),
            accent_primary: Color32::from_rgb(0x38, 0xD9, 0xB8),
            accent_secondary: Color32::from_rgb(0x8B, 0x9D, 0xFF),
            accent_on_primary: Color32::from_rgb(0x07, 0x13, 0x17),
            status_success: Color32::from_rgb(0x3C, 0xD0, 0x8C),
            status_warning: Color32::from_rgb(0xF0, 0xB8, 0x5A),
            status_danger: Color32::from_rgb(0xF4, 0x76, 0x84),
            modal_scrim: Color32::from_black_alpha(165),
        }
    } else {
        // Light theme — "Porcelain Mint"
        ThemeTokens {
            is_dark: false,
            bg_canvas: Color32::from_rgb(0xF4, 0xF7, 0xFA),
            bg_sidebar: Color32::from_rgb(0xEB, 0xF1, 0xF6),
            surface_1: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_2: Color32::from_rgb(0xF7, 0xFA, 0xFD),
            surface_3: Color32::from_rgb(0xEB, 0xF2, 0xF8),
            border_subtle: Color32::from_rgb(0xD4, 0xDF, 0xE9),
            border_strong: Color32::from_rgb(0xB4, 0xC5, 0xD6),
            text_primary: Color32::from_rgb(0x11, 0x1D, 0x2D),
            text_secondary: Color32::from_rgb(0x4C, 0x5F, 0x75),
            text_disabled: Color32::from_rgb(0x83, 0x94, 0xA7),
            accent_primary: Color32::from_rgb(0x0A, 0x7E, 0x6E),
            accent_secondary: Color32::from_rgb(0x4F, 0x62, 0xD4),
            accent_on_primary: Color32::WHITE,
            status_success: Color32::from_rgb(0x12, 0x7A, 0x52),
            status_warning: Color32::from_rgb(0x8A, 0x56, 0x08),
            status_danger: Color32::from_rgb(0xB8, 0x23, 0x36),
            modal_scrim: Color32::from_black_alpha(115),
        }
    }
}

pub fn apply_theme(
    ctx: &egui::Context,
    mode: ThemeMode,
    ui_scale: f32,
    reduce_motion: bool,
) -> ThemeTokens {
    let sys_dark = matches!(ctx.theme(), egui::Theme::Dark);
    let tokens = tokens_for(mode, sys_dark);

    let target_theme = if tokens.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    if mode != ThemeMode::System {
        ctx.set_theme(target_theme);
    }

    let mut visuals = if tokens.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = tokens.bg_canvas;
    visuals.window_fill = tokens.surface_1;
    visuals.window_stroke = Stroke::new(1.0, tokens.border_subtle);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_MODAL);
    visuals.extreme_bg_color = tokens.bg_sidebar;
    visuals.faint_bg_color = tokens.surface_2;

    visuals.widgets.noninteractive.bg_fill = tokens.surface_1;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, tokens.border_subtle);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.inactive.bg_fill = tokens.surface_2;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, tokens.border_subtle);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.hovered.bg_fill = tokens.surface_3;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.text_primary);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2, tokens.accent_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.active.bg_fill = tokens.surface_3;
    visuals.widgets.active.fg_stroke = Stroke::new(1.2, tokens.accent_primary);
    visuals.widgets.active.bg_stroke = Stroke::new(1.4, tokens.accent_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.selection.bg_fill = tokens.accent_primary.linear_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.2, tokens.accent_primary);

    ctx.set_pixels_per_point(ui_scale.clamp(0.9, 1.5));
    ctx.style_mut_of(target_theme, |style| {
        style.visuals = visuals;
        style.animation_time = if reduce_motion { 0.0 } else { 0.12 };
        style.spacing.item_spacing = egui::vec2(SPACE_SM, SPACE_SM);
        style.spacing.button_padding = egui::vec2(12.0, 6.5);
        style.spacing.interact_size.y = 32.0;
        style.spacing.scroll.bar_width = 6.0;
    });

    tokens
}

/// Computes WCAG 2.1 contrast ratio between two opaque RGB colors.
pub fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(c: Color32) -> f64 {
    fn channel(v: u8) -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_and_light_themes_meet_wcag_contrast_targets() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let t = tokens_for(mode, true);
            assert!(
                contrast_ratio(t.text_primary, t.bg_canvas) >= 7.0,
                "primary text on canvas for {mode:?}"
            );
            assert!(
                contrast_ratio(t.text_primary, t.surface_1) >= 7.0,
                "primary text on surface_1 for {mode:?}"
            );
            assert!(
                contrast_ratio(t.text_secondary, t.surface_1) >= 4.5,
                "secondary text on surface_1 for {mode:?}"
            );
            assert!(
                contrast_ratio(t.accent_on_primary, t.accent_primary) >= 4.5,
                "button label on accent_primary for {mode:?}"
            );
            assert!(
                contrast_ratio(t.status_success, t.surface_1) >= 4.5,
                "success label on surface_1 for {mode:?}"
            );
            assert!(
                contrast_ratio(t.status_warning, t.surface_1) >= 4.5,
                "warning label on surface_1 for {mode:?}"
            );
            assert!(
                contrast_ratio(t.status_danger, t.surface_1) >= 4.5,
                "danger label on surface_1 for {mode:?}"
            );
        }
    }

    #[test]
    fn bundled_vietnamese_fonts_are_configured_first() {
        let fonts = build_font_definitions();
        assert!(fonts.font_data.contains_key("noto_sans"));
        assert!(fonts.font_data.contains_key("noto_sans_mono"));

        let prop = fonts.families.get(&FontFamily::Proportional).unwrap();
        assert_eq!(prop.first().map(String::as_str), Some("noto_sans"));
        assert_eq!(prop.get(1).map(String::as_str), Some("noto_sans_mono"));

        let mono = fonts.families.get(&FontFamily::Monospace).unwrap();
        assert_eq!(mono.first().map(String::as_str), Some("noto_sans_mono"));
        assert_eq!(mono.get(1).map(String::as_str), Some("noto_sans"));

        let ctx = egui::Context::default();
        configure_fonts(&ctx);
    }
}
