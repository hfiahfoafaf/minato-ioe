use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

use crate::state::{ToastItem, ToastLevel};
use crate::theme::{RADIUS_CARD, RADIUS_CONTROL, RADIUS_MODAL, RADIUS_PILL, SPACE_MD, ThemeTokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn styled_button<'a>(
    label: &'a str,
    variant: ButtonVariant,
    tokens: &ThemeTokens,
) -> egui::Button<'a> {
    match variant {
        ButtonVariant::Primary => egui::Button::new(
            RichText::new(label)
                .strong()
                .color(tokens.accent_on_primary),
        )
        .fill(tokens.accent_primary)
        .stroke(Stroke::new(1.0, tokens.accent_primary))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .min_size(egui::vec2(0.0, 32.0)),
        ButtonVariant::Secondary => {
            egui::Button::new(RichText::new(label).color(tokens.text_primary))
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0, tokens.border_subtle))
                .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                .min_size(egui::vec2(0.0, 32.0))
        }
        ButtonVariant::Ghost => {
            egui::Button::new(RichText::new(label).color(tokens.text_secondary))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                .min_size(egui::vec2(0.0, 30.0))
        }
        ButtonVariant::Danger => {
            egui::Button::new(RichText::new(label).strong().color(if tokens.is_dark {
                tokens.bg_canvas
            } else {
                Color32::WHITE
            }))
            .fill(tokens.status_danger)
            .stroke(Stroke::new(1.0, tokens.status_danger))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(egui::vec2(0.0, 32.0))
        }
    }
}

pub fn icon_button(
    ui: &mut egui::Ui,
    glyph: &str,
    tooltip: &str,
    active: bool,
    tokens: &ThemeTokens,
) -> egui::Response {
    let fill = if active {
        tokens.accent_primary.linear_multiply(0.18)
    } else {
        tokens.surface_2
    };
    let border = if active {
        tokens.accent_primary
    } else {
        tokens.border_subtle
    };
    let text_col = if active {
        tokens.accent_primary
    } else {
        tokens.text_primary
    };
    ui.add(
        egui::Button::new(RichText::new(glyph).strong().color(text_col))
            .fill(fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(egui::vec2(30.0, 30.0)),
    )
    .on_hover_text(tooltip)
}

pub fn card_frame(tokens: &ThemeTokens) -> egui::Frame {
    egui::Frame::NONE
        .fill(tokens.surface_1)
        .stroke(Stroke::new(1.0, tokens.border_subtle))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(16))
}

pub fn raised_card_frame(tokens: &ThemeTokens, border_color: Color32) -> egui::Frame {
    egui::Frame::NONE
        .fill(tokens.surface_2)
        .stroke(Stroke::new(1.0, border_color))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(14))
}

pub fn status_badge(ui: &mut egui::Ui, label: &str, color: Color32) {
    let frame = egui::Frame::NONE
        .fill(color.linear_multiply(0.14))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.55)))
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(9, 3));
    frame.show(ui, |ui| {
        ui.label(RichText::new(label).small().strong().color(color));
    });
}

pub fn answer_pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    let frame = egui::Frame::NONE
        .fill(color.linear_multiply(0.14))
        .stroke(Stroke::new(1.2, color))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 7));
    frame.show(ui, |ui| {
        ui.label(RichText::new(label).size(15.0).strong().color(color));
    });
}

pub fn type_badge(ui: &mut egui::Ui, label: &str, tokens: &ThemeTokens) {
    if label.trim().is_empty() {
        return;
    }
    status_badge(ui, label, tokens.accent_secondary);
}

pub fn empty_state(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    title: &str,
    description: &str,
    cta_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    card_frame(tokens).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(title)
                    .size(16.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(description).color(tokens.text_secondary));
            if let Some(cta) = cta_label {
                ui.add_space(SPACE_MD);
                if ui
                    .add(styled_button(cta, ButtonVariant::Primary, tokens))
                    .clicked()
                {
                    clicked = true;
                }
            }
        });
    });
    clicked
}

pub fn sleek_progress_bar(ui: &mut egui::Ui, tokens: &ThemeTokens, fraction: f32) {
    let frac = fraction.clamp(0.0, 1.0);
    let desired = egui::vec2(ui.available_width().max(80.0), 5.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), tokens.border_subtle);
    if frac > 0.0 {
        let mut fill_rect = rect;
        fill_rect.set_width((rect.width() * frac).max(6.0));
        painter.rect_filled(fill_rect, CornerRadius::same(3), tokens.accent_primary);
    }
}

const PAIR_PALETTE_DARK: [Color32; 6] = [
    Color32::from_rgb(0x55, 0xC7, 0xE8),
    Color32::from_rgb(0x4B, 0xCB, 0x91),
    Color32::from_rgb(0x8C, 0x9C, 0xF7),
    Color32::from_rgb(0xE8, 0xB4, 0x5C),
    Color32::from_rgb(0xF1, 0x78, 0x82),
    Color32::from_rgb(0x5E, 0xD4, 0xC8),
];

const PAIR_PALETTE_LIGHT: [Color32; 6] = [
    Color32::from_rgb(0x08, 0x7F, 0xA5),
    Color32::from_rgb(0x14, 0x7C, 0x55),
    Color32::from_rgb(0x56, 0x6A, 0xD6),
    Color32::from_rgb(0x8B, 0x5A, 0x0B),
    Color32::from_rgb(0xB4, 0x23, 0x35),
    Color32::from_rgb(0x0E, 0x74, 0x90),
];

pub fn pair_arrow_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    idx: usize,
    left: &str,
    right: &str,
) -> bool {
    let palette = if tokens.is_dark {
        &PAIR_PALETTE_DARK
    } else {
        &PAIR_PALETTE_LIGHT
    };
    let color = palette[idx % palette.len()];
    let mut clicked = false;

    ui.horizontal_wrapped(|ui| {
        let l_resp = egui::Frame::NONE
            .fill(tokens.surface_1)
            .stroke(Stroke::new(1.0, color.linear_multiply(0.6)))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .inner_margin(Margin::symmetric(9, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    status_badge(ui, &format!("{}", idx + 1), color);
                    ui.label(RichText::new(left).strong().color(tokens.text_primary));
                });
            });

        let (arrow_rect, a_resp) =
            ui.allocate_exact_size(egui::vec2(28.0, 20.0), egui::Sense::click());
        let p = ui.painter();
        let cy = arrow_rect.center().y;
        let x1 = arrow_rect.left() + 3.0;
        let x2 = arrow_rect.right() - 8.0;
        p.circle_filled(egui::pos2(x1, cy), 2.3, color);
        p.line_segment(
            [egui::pos2(x1, cy), egui::pos2(x2, cy)],
            Stroke::new(2.0, color),
        );
        p.add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(x2 - 2.0, cy - 4.0),
                egui::pos2(arrow_rect.right() - 2.0, cy),
                egui::pos2(x2 - 2.0, cy + 4.0),
            ],
            color,
            Stroke::NONE,
        ));

        let r_resp = egui::Frame::NONE
            .fill(color.linear_multiply(0.12))
            .stroke(Stroke::new(1.0, color))
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .inner_margin(Margin::symmetric(9, 5))
            .show(ui, |ui| {
                ui.label(RichText::new(right).strong().color(color));
            });

        if l_resp.response.interact(egui::Sense::click()).clicked()
            || a_resp.clicked()
            || r_resp.response.interact(egui::Sense::click()).clicked()
        {
            clicked = true;
        }
    });
    clicked
}

/// Renders a dimmed modal backdrop and bounded centered frame.
/// Returns `true` if Escape was pressed and `dismiss_on_escape` is enabled.
pub fn show_modal_frame(
    ctx: &egui::Context,
    id_str: &str,
    title: &str,
    max_width: f32,
    dismiss_on_escape: bool,
    tokens: &ThemeTokens,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> bool {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique(format!("{id_str}_scrim")))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(rect, 0.0, tokens.modal_scrim);
        });

    egui::Area::new(egui::Id::unique(id_str))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0, tokens.border_subtle))
                .corner_radius(CornerRadius::same(RADIUS_MODAL))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.set_max_width(max_width.min((screen.width() - 32.0).max(280.0)));
                    ui.label(
                        RichText::new(title)
                            .size(16.0)
                            .strong()
                            .color(tokens.text_primary),
                    );
                    ui.add_space(8.0);
                    add_contents(ui);
                });
        });

    dismiss_on_escape && ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

pub fn render_toast_stack(
    ctx: &egui::Context,
    tokens: &ThemeTokens,
    toasts: &mut Vec<ToastItem>,
) -> bool {
    let now = std::time::Instant::now();
    toasts.retain(|t| t.persistent || now.duration_since(t.created_at) < t.ttl);
    if toasts.is_empty() {
        return false;
    }

    let mut dismiss_idx: Option<usize> = None;
    let visible_count = toasts.len().min(3);
    egui::Area::new(egui::Id::unique("genio_toast_stack"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
        .show(ctx, |ui| {
            ui.set_max_width(360.0);
            for (idx, toast) in toasts.iter().take(visible_count).enumerate() {
                let accent = match toast.level {
                    ToastLevel::Success => tokens.status_success,
                    ToastLevel::Info => tokens.accent_primary,
                    ToastLevel::Warning => tokens.status_warning,
                    ToastLevel::Error => tokens.status_danger,
                };
                egui::Frame::NONE
                    .fill(tokens.surface_2)
                    .stroke(Stroke::new(1.2, accent))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&toast.message).strong().color(accent));
                            if toast.persistent && ui.small_button("×").clicked() {
                                dismiss_idx = Some(idx);
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        });

    if let Some(i) = dismiss_idx
        && i < toasts.len()
    {
        toasts.remove(i);
    }

    toasts.iter().any(|t| !t.persistent)
}
