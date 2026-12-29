use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::AnalysisMode;
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, choice_option_row, empty_state, page_header,
    raised_card_frame, rich_question_label, segmented_tab, status_badge, styled_button, type_badge,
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
        page_header(
            ui,
            tokens,
            tr(lang, "Câu hỏi", "Questions"),
            tr(
                lang,
                "Kiểm tra chi tiết đề thi đã thu thập trước khi giải AI.",
                "Inspect captured exam questions before solving.",
            ),
        );
        ui.add_space(SPACE_MD);
        if empty_state(
            ui,
            tokens,
            tr(lang, "Chưa có dữ liệu câu hỏi", "No exam loaded"),
            tr(
                lang,
                "Vào mục Thu thập để bật lắng nghe trình duyệt, Import JSON, hoặc kéo-thả file .json vào cửa sổ.",
                "Go to Capture to listen to your browser, import JSON, or drag-drop a .json file onto this window.",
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

    // Top Exam Action Header
    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(exam.title.as_deref().unwrap_or("Exam Snapshot"))
                    .size(19.0)
                    .strong(),
            );
            status_badge(
                ui,
                &format!("{} {}", exam.questions.len(), tr(lang, "câu", "questions")),
                tokens.accent_primary,
            );
            if exam.shared_context_text().is_some() {
                status_badge(
                    ui,
                    tr(lang, "Có bài đọc chung", "Shared passage"),
                    tokens.status_success,
                );
            }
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
                    .hint_text(tr(lang, "Tìm nhanh câu hỏi...", "Filter questions..."))
                    .desired_width(180.0),
            );

            egui::ComboBox::from_id_salt("q_provider_select")
                .selected_text(
                    snap.config
                        .providers
                        .iter()
                        .find(|p| p.id == local.selected_provider_id)
                        .map(|p| format!("{} ({})", p.name, p.model))
                        .unwrap_or_else(|| {
                            tr(lang, "Chưa chọn provider", "Select provider").to_string()
                        }),
                )
                .show_ui(ui, |ui| {
                    for p in &snap.config.providers {
                        ui.selectable_value(
                            &mut local.selected_provider_id,
                            p.id.clone(),
                            format!("{} ({})", p.name, p.model),
                        );
                    }
                });

            for m in [
                AnalysisMode::QuickAnswer,
                AnalysisMode::Explain,
                AnalysisMode::DeepReview,
            ] {
                let lbl = match lang {
                    genio_domain::Language::Vi => m.label_vi(),
                    genio_domain::Language::En => m.label_en(),
                };
                if segmented_tab(ui, tokens, local.selected_analysis_mode == m, lbl).clicked() {
                    local.selected_analysis_mode = m;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                let can_analyze = !local.selected_provider_id.is_empty();
                if ui
                    .add_enabled(
                        can_analyze,
                        styled_button(
                            tr(lang, "◆ Phân tích AI", "◆ Analyze AI"),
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
            });
        });
    });

    ui.add_space(SPACE_SM);
    if let Some(shared_passage) = exam.shared_context_text() {
        accent_bar_card(ui, tokens, tokens.accent_primary, |ui| {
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
                        ui.label(
                            RichText::new(shared_passage)
                                .size(13.5)
                                .color(tokens.text_primary),
                        );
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
                || q.ioe_type_label_for(exam.game_type)
                    .to_ascii_lowercase()
                    .contains(&needle)
                || q.choices
                    .iter()
                    .any(|c| c.display_text().to_ascii_lowercase().contains(&needle))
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

    // Keyboard Up/Down navigation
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

    let list_height = (ui.available_height() - 24.0).clamp(240.0, 560.0);

    ui.columns(2, |cols| {
        card_frame(tokens).show(&mut cols[0], |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({}/{})",
                        tr(lang, "Danh sách câu hỏi", "Questions"),
                        filtered_indices.len(),
                        exam.questions.len()
                    ))
                    .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("↑ / ↓").small().color(tokens.text_disabled));
                });
            });
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("question_list_scroll")
                .max_height(list_height)
                .show(ui, |ui| {
                    for &i in &filtered_indices {
                        let q = &exam.questions[i];
                        let selected = i == local.selected_question_idx;
                        let text = q.prompt.as_clean_text();
                        let preview_text = if text.trim().is_empty()
                            && q.detect_mode(exam.game_type)
                                == genio_domain::QuestionMode::SentenceSort
                            && !q.choices.is_empty()
                        {
                            q.choices
                                .iter()
                                .map(|c| c.content.as_clean_text())
                                .filter(|s| !s.trim().is_empty())
                                .collect::<Vec<_>>()
                                .join(" / ")
                        } else {
                            text
                        };
                        let short: String = preview_text.chars().take(68).collect();
                        let border = if selected {
                            tokens.accent_primary
                        } else {
                            tokens.border_subtle
                        };
                        let resp = raised_card_frame(tokens, border)
                            .fill(if selected {
                                tokens.accent_primary.linear_multiply(0.11)
                            } else {
                                tokens.surface_2
                            })
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    status_badge(
                                        ui,
                                        &format!("#{}", i + 1),
                                        if selected {
                                            tokens.accent_primary
                                        } else {
                                            tokens.text_secondary
                                        },
                                    );
                                    type_badge(ui, q.ioe_type_label_for(exam.game_type), tokens);
                                });
                                ui.add_space(3.0);
                                ui.label(RichText::new(short).small().color(if selected {
                                    tokens.text_primary
                                } else {
                                    tokens.text_secondary
                                }));
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.clicked() {
                            local.selected_question_idx = i;
                            local.expanded_media_idx = None;
                        }
                        ui.add_space(5.0);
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
                        status_badge(
                            ui,
                            &format!("{} #{}", tr(lang, "Câu", "Q"), q.index + 1),
                            tokens.accent_primary,
                        );
                        type_badge(ui, q.ioe_type_label_for(exam.game_type), tokens);
                        ui.label(
                            RichText::new(format!("ID: {}", q.id))
                                .monospace()
                                .small()
                                .color(tokens.text_disabled),
                        );
                    });
                    ui.add_space(SPACE_MD);

                    if let Some(ref desc) = q.description {
                        let d_txt = desc.as_clean_text();
                        if !d_txt.trim().is_empty() {
                            accent_bar_card(ui, tokens, tokens.accent_secondary, |ui| {
                                rich_question_label(ui, tokens, &d_txt, 13.0);
                            });
                            ui.add_space(SPACE_SM);
                        }
                    }

                    rich_question_label(ui, tokens, &q.prompt.as_clean_text(), 15.0);
                    ui.add_space(SPACE_MD);

                    if !q.media.is_empty() {
                        ui.label(
                            RichText::new(tr(lang, "Tài nguyên Media", "Media Assets"))
                                .small()
                                .strong()
                                .color(tokens.text_secondary),
                        );
                        ui.add_space(4.0);
                        for (m_idx, m) in q.media.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let shown = local.expanded_media_idx == Some(m_idx);
                                if ui
                                    .add(styled_button(
                                        if shown {
                                            tr(lang, "Ẩn liên kết", "Hide link")
                                        } else {
                                            tr(lang, "Xem liên kết", "Reveal link")
                                        },
                                        ButtonVariant::Secondary,
                                        tokens,
                                    ))
                                    .clicked()
                                {
                                    local.expanded_media_idx =
                                        if shown { None } else { Some(m_idx) };
                                }
                                status_badge(ui, &format!("{:?}", m.kind), tokens.accent_secondary);
                            });
                            if local.expanded_media_idx == Some(m_idx) {
                                if m.safe_scheme {
                                    ui.hyperlink(&m.url);
                                } else {
                                    ui.label(RichText::new(&m.url).color(tokens.status_danger));
                                }
                            }
                        }
                        ui.add_space(SPACE_MD);
                    }

                    if !q.choices.is_empty() {
                        let choices_heading = match q.detect_mode(exam.game_type) {
                            genio_domain::QuestionMode::SentenceSort => {
                                tr(lang, "Thẻ từ cần sắp xếp", "Word tiles to arrange")
                            }
                            genio_domain::QuestionMode::MatchingPairs => {
                                tr(lang, "Các mục ghép cặp", "Matching items")
                            }
                            _ => tr(lang, "Các phương án lựa chọn", "Choices"),
                        };
                        ui.label(
                            RichText::new(choices_heading)
                                .small()
                                .strong()
                                .color(tokens.text_secondary),
                        );
                        ui.add_space(5.0);
                        for c in &q.choices {
                            choice_option_row(ui, tokens, &c.label, &c.display_text(), false);
                            ui.add_space(5.0);
                        }
                    }

                    ui.add_space(SPACE_SM);
                    ui.collapsing(
                        tr(lang, "Chi tiết nguồn (Metadata)", "Source Metadata"),
                        |ui| {
                            ui.monospace(format!(
                                "type: {:?} | format: {:?} | points: {:?}",
                                q.kind, q.format, q.points
                            ));
                            for (k, v) in &q.source_metadata.fields {
                                ui.monospace(format!("{k}: {v}"));
                            }
                        },
                    );
                });
        });
    });
}
