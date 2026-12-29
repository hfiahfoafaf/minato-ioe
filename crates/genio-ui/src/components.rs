use egui::{Align2, Color32, CornerRadius, FontId, Margin, RichText, Stroke, TextFormat, pos2};

use crate::state::{ToastItem, ToastLevel};
use crate::theme::{
    RADIUS_CARD, RADIUS_CONTROL, RADIUS_MODAL, RADIUS_PILL, SPACE_MD, SPACE_SM, ThemeTokens,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Custom vector brand squircle mark for Minato IOE (crisp at all HiDPI scales).
pub fn brand_logo(ui: &mut egui::Ui, tokens: &ThemeTokens, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let p = ui.painter();
    let rad = (size * 0.28).round().clamp(4.0, 12.0) as u8;
    p.rect_filled(rect, CornerRadius::same(rad), tokens.accent_primary);

    // Subtle geometric "M" monogram drawn with crisp vector strokes
    let pad = size * 0.24;
    let l = rect.left() + pad;
    let r = rect.right() - pad;
    let t = rect.top() + pad + 1.0;
    let b = rect.bottom() - pad;
    let cx = rect.center().x;
    let mid_y = rect.center().y + size * 0.04;
    let stroke = Stroke::new((size * 0.095).max(1.8), tokens.accent_on_primary);

    p.line_segment([pos2(l, b), pos2(l, t)], stroke);
    p.line_segment([pos2(l, t), pos2(cx, mid_y)], stroke);
    p.line_segment([pos2(cx, mid_y), pos2(r, t)], stroke);
    p.line_segment([pos2(r, t), pos2(r, b)], stroke);
}

/// Full-width modern sidebar navigation row with active pill and crisp left accent indicator.
pub fn nav_item(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: &str,
    label: &str,
    active: bool,
    compact: bool,
    badge: Option<(&str, Color32)>,
) -> egui::Response {
    let width = ui.available_width().max(38.0);
    let height = 36.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let bg = if active {
            tokens
                .accent_primary
                .linear_multiply(if tokens.is_dark { 0.16 } else { 0.12 })
        } else if resp.hovered() {
            tokens.surface_2
        } else {
            Color32::TRANSPARENT
        };
        if bg != Color32::TRANSPARENT {
            p.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), bg);
        }

        if active {
            let bar = egui::Rect::from_min_max(
                pos2(rect.left() + 2.0, rect.top() + 7.0),
                pos2(rect.left() + 5.0, rect.bottom() - 7.0),
            );
            p.rect_filled(bar, CornerRadius::same(2), tokens.accent_primary);
        }

        let icon_col = if active {
            tokens.accent_primary
        } else if resp.hovered() {
            tokens.text_primary
        } else {
            tokens.text_secondary
        };
        let text_col = if active || resp.hovered() {
            tokens.text_primary
        } else {
            tokens.text_secondary
        };

        if compact {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                icon,
                FontId::proportional(15.0),
                icon_col,
            );
        } else {
            p.text(
                pos2(rect.left() + 14.0, rect.center().y),
                Align2::LEFT_CENTER,
                icon,
                FontId::proportional(14.0),
                icon_col,
            );
            p.text(
                pos2(rect.left() + 36.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.5),
                text_col,
            );
            if let Some((b_txt, b_col)) = badge {
                let badge_w = (b_txt.len() as f32 * 6.5 + 12.0).max(20.0);
                let b_rect = egui::Rect::from_min_max(
                    pos2(rect.right() - badge_w - 8.0, rect.center().y - 9.0),
                    pos2(rect.right() - 8.0, rect.center().y + 9.0),
                );
                p.rect_filled(b_rect, CornerRadius::same(9), b_col.linear_multiply(0.18));
                p.text(
                    b_rect.center(),
                    Align2::CENTER_CENTER,
                    b_txt,
                    FontId::proportional(10.5),
                    b_col,
                );
            }
        }
    }

    if compact {
        resp.on_hover_text(label)
    } else {
        resp
    }
}

/// Modern pill toggle switch (Libadwaita / desktop style) with clickable label.
pub fn toggle_switch(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    value: &mut bool,
    label: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let desired = egui::vec2(38.0, 22.0);
        let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
        if resp.clicked() {
            *value = !*value;
            changed = true;
        }
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let track_col = if *value {
                tokens.accent_primary
            } else if resp.hovered() {
                tokens.border_strong
            } else {
                tokens.border_subtle
            };
            p.rect_filled(rect, CornerRadius::same(11), track_col);
            let cx = if *value {
                rect.right() - 11.0
            } else {
                rect.left() + 11.0
            };
            let thumb_col = if *value {
                tokens.accent_on_primary
            } else {
                tokens.text_primary
            };
            p.circle_filled(pos2(cx, rect.center().y), 7.5, thumb_col);
        }

        let lbl_resp = ui.add(
            egui::Label::new(RichText::new(label).color(tokens.text_primary))
                .sense(egui::Sense::click()),
        );
        if lbl_resp.clicked() {
            *value = !*value;
            changed = true;
        }
    });
    changed
}

/// Crisp segmented pill tab button.
pub fn segmented_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    selected: bool,
    label: &str,
) -> egui::Response {
    let fill = if selected {
        tokens
            .accent_primary
            .linear_multiply(if tokens.is_dark { 0.18 } else { 0.14 })
    } else {
        Color32::TRANSPARENT
    };
    let border = if selected {
        Stroke::new(1.0, tokens.accent_primary.linear_multiply(0.75))
    } else {
        Stroke::NONE
    };
    let text_col = if selected {
        tokens.accent_primary
    } else {
        tokens.text_secondary
    };
    ui.add(
        egui::Button::new(RichText::new(label).strong().size(12.5).color(text_col))
            .fill(fill)
            .stroke(border)
            .corner_radius(CornerRadius::same(RADIUS_CONTROL))
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

/// Consistent header block for every page.
pub fn page_header(ui: &mut egui::Ui, tokens: &ThemeTokens, title: &str, subtitle: &str) {
    ui.label(
        RichText::new(title)
            .size(22.0)
            .strong()
            .color(tokens.text_primary),
    );
    if !subtitle.is_empty() {
        ui.add_space(2.0);
        ui.label(
            RichText::new(subtitle)
                .size(13.0)
                .color(tokens.text_secondary),
        );
    }
}

/// Compact KPI metric tile with top accent bar for the Overview dashboard.
pub fn kpi_tile(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: &str,
    label: &str,
    value: &str,
    detail: &str,
    accent: Color32,
) {
    let frame_resp = egui::Frame::NONE
        .fill(tokens.surface_1)
        .stroke(Stroke::new(1.0, tokens.border_subtle))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).size(13.0).strong().color(accent));
                ui.label(RichText::new(label).size(12.0).color(tokens.text_secondary));
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(value)
                    .size(17.5)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(2.0);
            ui.label(RichText::new(detail).small().color(tokens.text_disabled));
        });

    let top_rect = egui::Rect::from_min_max(
        pos2(
            frame_resp.response.rect.left() + 14.0,
            frame_resp.response.rect.top() + 1.0,
        ),
        pos2(
            frame_resp.response.rect.left() + 54.0,
            frame_resp.response.rect.top() + 3.5,
        ),
    );
    ui.painter()
        .rect_filled(top_rect, CornerRadius::same(2), accent);
}

/// Card container with a crisp 3px left status/accent stripe.
pub fn accent_bar_card(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    accent: Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let inner = egui::Frame::NONE
        .fill(tokens.surface_1)
        .stroke(Stroke::new(1.0, tokens.border_subtle))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin {
            left: 18,
            right: 15,
            top: 13,
            bottom: 13,
        })
        .show(ui, add_contents);

    let bar_rect = egui::Rect::from_min_max(
        pos2(
            inner.response.rect.left() + 2.0,
            inner.response.rect.top() + 10.0,
        ),
        pos2(
            inner.response.rect.left() + 5.5,
            inner.response.rect.bottom() - 10.0,
        ),
    );
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(2), accent);
    inner.response
}

/// Renders IOE text with `【underlined】` highlights and `___`/`*` blank pills.
pub fn rich_question_label(ui: &mut egui::Ui, tokens: &ThemeTokens, raw: &str, font_size: f32) {
    let mut job = egui::text::LayoutJob::default();
    let base_fmt = TextFormat {
        font_id: FontId::proportional(font_size),
        color: tokens.text_primary,
        ..Default::default()
    };
    let ul_fmt = TextFormat {
        font_id: FontId::proportional(font_size),
        color: tokens.accent_primary,
        underline: Stroke::new(1.8, tokens.accent_primary),
        ..Default::default()
    };
    let blank_fmt = TextFormat {
        font_id: FontId::monospace(font_size),
        color: tokens.accent_primary,
        background: tokens.accent_primary.linear_multiply(0.14),
        ..Default::default()
    };

    let mut rest = raw;
    while !rest.is_empty() {
        let next_ul = rest.find('【');
        let next_blank = rest.find("___").or_else(|| rest.find('*'));
        let next_pos = match (next_ul, next_blank) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(pos) = next_pos else {
            job.append(rest, 0.0, base_fmt.clone());
            break;
        };
        if pos > 0 {
            job.append(&rest[..pos], 0.0, base_fmt.clone());
            rest = &rest[pos..];
        }
        if let Some(after_open) = rest.strip_prefix('【')
            && let Some(close_idx) = after_open.find('】')
        {
            job.append(&after_open[..close_idx], 0.0, ul_fmt.clone());
            rest = &after_open[close_idx + '】'.len_utf8()..];
            continue;
        }
        if rest.starts_with("___") {
            let count = rest.bytes().take_while(|&b| b == b'_').count();
            job.append(" ___ ", 0.0, blank_fmt.clone());
            rest = &rest[count..];
            continue;
        }
        if rest.starts_with('*') {
            let count = rest.bytes().take_while(|&b| b == b'*').count();
            let marker = if count > 1 {
                format!(" {} ", "_".repeat(count.min(8)))
            } else {
                " ___ ".to_string()
            };
            job.append(&marker, 0.0, blank_fmt.clone());
            rest = &rest[count..];
            continue;
        }
        // Fallback: consume 1 char
        let ch_len = rest.chars().next().map(char::len_utf8).unwrap_or(1);
        job.append(&rest[..ch_len], 0.0, base_fmt.clone());
        rest = &rest[ch_len..];
    }

    ui.label(job);
}

/// Styled choice option card with letter badge (`A`, `B`, `C`, `D`).
pub fn choice_option_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    text: &str,
    highlighted: bool,
) {
    let border = if highlighted {
        tokens.status_success
    } else {
        tokens.border_subtle
    };
    let fill = if highlighted {
        tokens.status_success.linear_multiply(0.10)
    } else {
        tokens.surface_2
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let badge_col = if highlighted {
                    tokens.status_success
                } else {
                    tokens.accent_primary
                };
                status_badge(ui, label, badge_col);
                rich_question_label(ui, tokens, text, 13.5);
            });
        });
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
        .min_size(egui::vec2(0.0, 33.0)),
        ButtonVariant::Secondary => {
            egui::Button::new(RichText::new(label).color(tokens.text_primary))
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0, tokens.border_subtle))
                .corner_radius(CornerRadius::same(RADIUS_CONTROL))
                .min_size(egui::vec2(0.0, 33.0))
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
            .min_size(egui::vec2(0.0, 33.0))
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
            .min_size(egui::vec2(32.0, 32.0)),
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
        .stroke(Stroke::new(1.0, color.linear_multiply(0.48)))
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(9, 3));
    frame.show(ui, |ui| {
        ui.label(RichText::new(label).small().strong().color(color));
    });
}

pub fn answer_pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    let frame = egui::Frame::NONE
        .fill(color.linear_multiply(0.13))
        .stroke(Stroke::new(1.2, color.linear_multiply(0.85)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8));
    frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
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
        ui.set_min_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            status_badge(ui, "◈", tokens.accent_primary);
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new(title)
                    .size(16.5)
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
            ui.add_space(14.0);
        });
    });
    clicked
}

pub fn sleek_progress_bar(ui: &mut egui::Ui, tokens: &ThemeTokens, fraction: f32) {
    let frac = fraction.clamp(0.0, 1.0);
    let desired = egui::vec2(ui.available_width().max(80.0), 6.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), tokens.border_subtle);
    if frac > 0.0 {
        let mut fill_rect = rect;
        fill_rect.set_width((rect.width() * frac).max(8.0));
        painter.rect_filled(fill_rect, CornerRadius::same(3), tokens.accent_primary);
    }
}

const PAIR_PALETTE_DARK: [Color32; 6] = [
    Color32::from_rgb(0x38, 0xD9, 0xB8),
    Color32::from_rgb(0x55, 0xC7, 0xE8),
    Color32::from_rgb(0x8B, 0x9D, 0xFF),
    Color32::from_rgb(0xF0, 0xB8, 0x5A),
    Color32::from_rgb(0xF4, 0x76, 0x84),
    Color32::from_rgb(0x5E, 0xD4, 0xC8),
];

const PAIR_PALETTE_LIGHT: [Color32; 6] = [
    Color32::from_rgb(0x0A, 0x7E, 0x6E),
    Color32::from_rgb(0x08, 0x7F, 0xA5),
    Color32::from_rgb(0x4F, 0x62, 0xD4),
    Color32::from_rgb(0x8A, 0x56, 0x08),
    Color32::from_rgb(0xB8, 0x23, 0x36),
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
            .fill(tokens.surface_2)
            .stroke(Stroke::new(1.0, color.linear_multiply(0.55)))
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
        p.circle_filled(pos2(x1, cy), 2.3, color);
        p.line_segment([pos2(x1, cy), pos2(x2, cy)], Stroke::new(2.0, color));
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(x2 - 2.0, cy - 4.0),
                pos2(arrow_rect.right() - 2.0, cy),
                pos2(x2 - 2.0, cy + 4.0),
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
        .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(tokens.surface_2)
                .stroke(Stroke::new(1.0, tokens.border_strong))
                .corner_radius(CornerRadius::same(RADIUS_MODAL))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.set_max_width(max_width.min((screen.width() - 32.0).max(280.0)));
                    ui.label(
                        RichText::new(title)
                            .size(16.5)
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
        .anchor(Align2::RIGHT_BOTTOM, egui::vec2(-18.0, -18.0))
        .show(ctx, |ui| {
            ui.set_max_width(380.0);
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
                    .corner_radius(CornerRadius::same(11))
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("●").small().color(accent));
                            ui.label(
                                RichText::new(&toast.message)
                                    .strong()
                                    .color(tokens.text_primary),
                            );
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
