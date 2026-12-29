use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::AnalysisMode;
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, card_frame, empty_state, status_badge, styled_button, type_badge,
};
use crate::state::{NavPage, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_questions(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;
    let Some(ref exam) = snap.current_exam else {
        if empty_state(
            ui,
            tokens,
            tr(lang, "Chưa có dữ liệu câu hỏi", "No exam loaded"),
            tr(
                lang,
                "Vào mục Thu thập để Import JSON, kéo-thả file .json vào cửa sổ, hoặc kết nối trình duyệt.",
                "Go to Capture to import JSON, drag-drop a .json file onto this window, or connect a browser.",
            ),
            Some(tr(lang, "Đi tới Thu thập", "Go to Capture")),
        ) {
            local.current_page = NavPage::Capture;
        }
        return;
    };

    if local.selected_provider_id.is_empty()
        && let Some(ref def) = snap.config.default_provider_id
    {
        local.selected_provider_id = def.clone();
    }

    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(exam.title.as_deref().unwrap_or("Exam Snapshot"))
                    .size(18.0)
                    .strong(),
            );
            status_badge(
                ui,
                &format!("{} {}", exam.questions.len(), tr(lang, "câu", "questions")),
                tokens.accent_primary,
            );
            if !exam.warnings.is_empty() {
                status_badge(
                    ui,
                    &format!("{} warnings", exam.warnings.len()),
                    tokens.status_warning,
                );
            }
            if let Some(ref dup) = snap.duplicate_capture_warning {
                status_badge(ui, dup, tokens.status_warning);
            }
        });
        ui.add_space(SPACE_SM);

        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut local.question_search)
                    .hint_text(tr(lang, "Tìm câu hỏi...", "Filter questions..."))
                    .desired_width(160.0),
            );
            ui.label("Provider:");
            egui::ComboBox::from_id_salt("q_provider_select")
                .selected_text(
                    snap.config
                        .providers
                        .iter()
                        .find(|p| p.id == local.selected_provider_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or(tr(lang, "Chưa chọn provider", "Select provider")),
                )
                .show_ui(ui, |ui| {
                    for p in &snap.config.providers {
                        ui.selectable_value(&mut local.selected_provider_id, p.id.clone(), &p.name);
                    }
                });

            ui.label("Mode:");
            egui::ComboBox::from_id_salt("q_mode_select")
                .selected_text(match lang {
                    genio_domain::Language::Vi => local.selected_analysis_mode.label_vi(),
                    genio_domain::Language::En => local.selected_analysis_mode.label_en(),
                })
                .show_ui(ui, |ui| {
                    for m in [
                        AnalysisMode::QuickAnswer,
                        AnalysisMode::Explain,
                        AnalysisMode::DeepReview,
                    ] {
                        let lbl = match lang {
                            genio_domain::Language::Vi => m.label_vi(),
                            genio_domain::Language::En => m.label_en(),
                        };
                        ui.selectable_value(&mut local.selected_analysis_mode, m, lbl);
                    }
                });

            let can_analyze = !local.selected_provider_id.is_empty();
            if ui
                .add_enabled(
                    can_analyze,
                    styled_button(
                        tr(lang, "Phân tích AI", "Analyze"),
                        ButtonVariant::Primary,
                        tokens,
                    ),
                )
                .clicked()
            {
                let c = ctrl.clone();
                let ex = exam.clone();
                let pid = local.selected_provider_id.clone();
                let mode = local.selected_analysis_mode;
                rt.spawn(async move {
                    if let Err(e) = c.start_analysis(ex, &pid, mode).await {
                        c.push_notification(
                            genio_domain::NotificationLevel::Error,
                            "Analyze",
                            &e.details().user_message,
                            e.details().action,
                        );
                    }
                });
                local.current_page = NavPage::Results;
            }

            if ui
                .add(styled_button(
                    tr(lang, "Nhập lại", "Re-import"),
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                local.current_page = NavPage::Capture;
            }
            if ui
                .add(styled_button(
                    tr(lang, "Xóa", "Clear"),
                    ButtonVariant::Ghost,
                    tokens,
                ))
                .clicked()
            {
                ctrl.clear_current_exam();
            }
        });
    });

    ui.add_space(SPACE_MD);
    if let Some(shared_passage) = exam.shared_context_text() {
        card_frame(tokens).show(ui, |ui| {
            egui::CollapsingHeader::new(
                RichText::new(tr(
                    lang,
                    "Bài đọc / Ngữ cảnh chung (áp dụng cho toàn bộ bài thi)",
                    "Shared Reading Passage / Context (applies to all questions)",
                ))
                .strong()
                .color(tokens.accent_primary),
            )
            .default_open(false)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("shared_passage_scroll")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(shared_passage).color(tokens.text_primary));
                    });
            });
        });
        ui.add_space(SPACE_SM);
    }
    if exam.questions.is_empty() {
        return;
    }

    let needle = local.question_search.trim().to_ascii_lowercase();
    let filtered_indices: Vec<usize> = exam
        .questions
        .iter()
        .enumerate()
        .filter(|(_, q)| {
            needle.is_empty()
                || q.prompt
                    .as_clean_text()
                    .to_ascii_lowercase()
                    .contains(&needle)
                || q.id.to_ascii_lowercase().contains(&needle)
                || q.ioe_type_label().to_ascii_lowercase().contains(&needle)
        })
        .map(|(i, _)| i)
        .collect();

    if filtered_indices.is_empty() {
        empty_state(
            ui,
            tokens,
            tr(lang, "Không có câu hỏi phù hợp", "No matching questions"),
            tr(
                lang,
                "Thử xóa bộ lọc tìm kiếm để hiển thị lại toàn bộ danh sách.",
                "Clear the search filter to show all questions again.",
            ),
            None,
        );
        return;
    }

    if !filtered_indices.contains(&local.selected_question_idx) {
        local.selected_question_idx = filtered_indices[0];
    }

    // Keyboard Up/Down navigation when text input doesn't have focus
    if !ui.ctx().egui_wants_keyboard_input()
        && let Some(pos) = filtered_indices
            .iter()
            .position(|&i| i == local.selected_question_idx)
    {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) && pos + 1 < filtered_indices.len() {
            local.selected_question_idx = filtered_indices[pos + 1];
            local.expanded_media_idx = None;
        } else if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && pos > 0 {
            local.selected_question_idx = filtered_indices[pos - 1];
            local.expanded_media_idx = None;
        }
    }

    let list_height = (ui.available_height() - 28.0).clamp(240.0, 520.0);

    ui.columns(2, |cols| {
        card_frame(tokens).show(&mut cols[0], |ui| {
            ui.label(
                RichText::new(format!(
                    "{} ({}/{})",
                    tr(lang, "Danh sách câu hỏi", "Questions"),
                    filtered_indices.len(),
                    exam.questions.len()
                ))
                .strong(),
            );
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("question_list_scroll")
                .max_height(list_height)
                .show(ui, |ui| {
                    for &i in &filtered_indices {
                        let q = &exam.questions[i];
                        let selected = i == local.selected_question_idx;
                        let text = q.prompt.as_clean_text();
                        let short: String = text.chars().take(54).collect();
                        if ui
                            .selectable_label(
                                selected,
                                format!("#{} [{}] {}", i + 1, q.ioe_type_label(), short),
                            )
                            .clicked()
                        {
                            local.selected_question_idx = i;
                            local.expanded_media_idx = None;
                        }
                    }
                });
        });

        let q = &exam.questions[local.selected_question_idx];
        card_frame(tokens).show(&mut cols[1], |ui| {
            ScrollArea::vertical()
                .id_salt("question_detail_scroll")
                .max_height(list_height + 24.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} #{} (ID: {})",
                                tr(lang, "Câu", "Question"),
                                q.index + 1,
                                q.id
                            ))
                            .size(16.0)
                            .strong(),
                        );
                        type_badge(ui, q.ioe_type_label(), tokens);
                    });
                    ui.add_space(SPACE_SM);
                    if let Some(ref desc) = q.description {
                        let d_txt = desc.as_clean_text();
                        if !d_txt.trim().is_empty() {
                            ui.label(RichText::new(d_txt).color(tokens.text_secondary));
                            ui.add_space(4.0);
                        }
                    }
                    ui.label(RichText::new(q.prompt.as_clean_text()).size(14.5));
                    ui.add_space(SPACE_SM);

                    if !q.media.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Media (bấm để xem liên kết):",
                                "Media (click to reveal link):",
                            ))
                            .strong(),
                        );
                        for (m_idx, m) in q.media.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let shown = local.expanded_media_idx == Some(m_idx);
                                if ui
                                    .small_button(if shown {
                                        tr(lang, "Ẩn media", "Hide media")
                                    } else {
                                        tr(lang, "Xem media", "Show media")
                                    })
                                    .clicked()
                                {
                                    local.expanded_media_idx =
                                        if shown { None } else { Some(m_idx) };
                                }
                                ui.label(format!("{:?}", m.kind));
                            });
                            if local.expanded_media_idx == Some(m_idx) {
                                if m.safe_scheme {
                                    ui.hyperlink(&m.url);
                                } else {
                                    ui.label(RichText::new(&m.url).color(tokens.status_danger));
                                }
                            }
                        }
                        ui.add_space(SPACE_SM);
                    }

                    if !q.choices.is_empty() {
                        ui.label(RichText::new(tr(lang, "Lựa chọn:", "Choices:")).strong());
                        for c in &q.choices {
                            ui.label(format!("  {}. {}", c.label, c.content.as_clean_text()));
                        }
                    }

                    ui.add_space(SPACE_SM);
                    ui.collapsing(tr(lang, "Chi tiết nguồn", "Source details"), |ui| {
                        ui.label(format!(
                            "type: {:?} | format: {:?} | points: {:?}",
                            q.kind, q.format, q.points
                        ));
                        for (k, v) in &q.source_metadata.fields {
                            ui.monospace(format!("{k}: {v}"));
                        }
                    });
                });
        });
    });
}
