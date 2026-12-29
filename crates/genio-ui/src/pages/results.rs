use std::collections::HashMap;
use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::{AnalysisMode, ValidationStatus};
use genio_storage::export_result_csv;
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, answer_pill, card_frame, empty_state, page_header,
    pair_arrow_row, raised_card_frame, rich_question_label, segmented_tab, sleek_progress_bar,
    status_badge, styled_button, type_badge,
};
use crate::state::{NavPage, ResultTab, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_results(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;

    if !snap.active_jobs.is_empty() {
        accent_bar_card(ui, tokens, tokens.accent_primary, |ui| {
            for job in &snap.active_jobs {
                let elapsed_ms = (chrono::Utc::now() - job.created_at)
                    .num_milliseconds()
                    .max(0);
                let frac = (elapsed_ms as f32 / 3500.0).clamp(0.10, 0.92);
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(format!(
                            "{} ({:.1}s) — {} · {}",
                            tr(lang, "Đang giải live", "Solving live"),
                            elapsed_ms as f64 / 1000.0,
                            job.exam_title.as_deref().unwrap_or("IOE Exam"),
                            job.provider_name
                        ))
                        .strong()
                        .color(tokens.accent_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(styled_button(
                                tr(lang, "Hủy", "Cancel"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            let c = ctrl.clone();
                            let jid = job.job_id;
                            rt.spawn(async move {
                                c.cancel_job(jid).await;
                            });
                        }
                    });
                });
                ui.add_space(6.0);
                sleek_progress_bar(ui, tokens, frac);
            }
        });
        ui.add_space(SPACE_SM);
    }

    let Some(ref res) = snap.current_result else {
        if let Some(ref exam) = snap.current_exam {
            card_frame(tokens).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(
                            exam.title
                                .as_deref()
                                .unwrap_or(tr(lang, "Đề thi đã bắt được", "Captured exam")),
                        )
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
                });
                ui.add_space(SPACE_SM);
                if snap.active_jobs.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Đề thi đã sẵn sàng. Bấm Giải ngay hoặc mở trang Câu hỏi để xem chi tiết.",
                            "Exam loaded. Click Solve now or open Questions to review details.",
                        ))
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    if !local.selected_provider_id.is_empty()
                        && ui
                            .add(styled_button(
                                tr(lang, "◆ Giải ngay bằng AI", "◆ Solve now"),
                                ButtonVariant::Primary,
                                tokens,
                            ))
                            .clicked()
                    {
                        let c = ctrl.clone();
                        let ex = exam.clone();
                        let pid = local.selected_provider_id.clone();
                        let mode = local.selected_analysis_mode;
                        rt.spawn(async move {
                            let _ = c.start_analysis(ex, &pid, mode).await;
                        });
                    }
                } else {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Đang chờ AI trả lời — các câu hỏi vừa bắt được:",
                            "Waiting for AI response — captured questions:",
                        ))
                        .color(tokens.text_secondary),
                    );
                }
                ui.add_space(SPACE_SM);
                ui.separator();
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("pending_exam_questions")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for q in &exam.questions {
                            ui.horizontal_wrapped(|ui| {
                                status_badge(
                                    ui,
                                    &format!("#{}", q.index + 1),
                                    tokens.accent_primary,
                                );
                                type_badge(ui, q.ioe_type_label_for(exam.game_type), tokens);
                                rich_question_label(ui, tokens, &q.prompt.as_clean_text(), 13.5);
                            });
                            ui.add_space(4.0);
                        }
                    });
            });
        } else {
            page_header(
                ui,
                tokens,
                tr(lang, "Bảng đáp án", "Answers"),
                tr(
                    lang,
                    "Đáp án chi tiết, giải thích tiếng Việt và cặp nối sẽ tự động hiển thị tại đây.",
                    "Validated answers, Vietnamese explanations, and matching pairs appear here automatically.",
                ),
            );
            ui.add_space(SPACE_MD);
            if empty_state(
                ui,
                tokens,
                tr(lang, "Chưa có kết quả phân tích", "No analysis results yet"),
                tr(
                    lang,
                    "Mở bài thi trên trình duyệt đang lắng nghe hoặc Import JSON để xem bảng đáp án.",
                    "Open an exam in the listening browser or import JSON to view answers.",
                ),
                Some(tr(lang, "Đi tới Thu thập", "Go to Capture")),
            ) {
                local.current_page = NavPage::Capture;
            }
        }
        return;
    };

    if local.selected_provider_id.is_empty() {
        local.selected_provider_id = res.provider_profile_id.clone();
    }

    let total_count = res.items.len();
    let valid_count = res
        .items
        .iter()
        .filter(|i| i.validation_status == ValidationStatus::Valid)
        .count();
    let failed_count = total_count.saturating_sub(valid_count);

    // Compact Results Header Card
    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(res.exam_title.as_deref().unwrap_or("Results"))
                    .size(19.0)
                    .strong(),
            );
            let accuracy_col = if failed_count == 0 && total_count > 0 {
                tokens.status_success
            } else if valid_count > 0 {
                tokens.status_warning
            } else {
                tokens.status_danger
            };
            status_badge(
                ui,
                &format!(
                    "{valid_count}/{total_count} {}",
                    tr(lang, "hợp lệ", "valid")
                ),
                accuracy_col,
            );
            status_badge(
                ui,
                &format!("{} ms", res.duration_ms),
                tokens.accent_primary,
            );
            status_badge(ui, &res.model, tokens.accent_secondary);
        });
        ui.add_space(SPACE_SM);

        // Segmented Tabs + Primary Actions
        ui.horizontal_wrapped(|ui| {
            for (tab, lbl) in [
                (
                    ResultTab::QuickBoard,
                    tr(lang, "Đáp án nhanh", "Quick Board"),
                ),
                (ResultTab::Summary, tr(lang, "Tóm tắt", "Summary")),
                (ResultTab::PerQuestion, tr(lang, "Từng câu", "Per Question")),
                (ResultTab::Diagnostics, "Diagnostics"),
            ] {
                if segmented_tab(ui, tokens, local.result_tab == tab, lbl).clicked() {
                    local.result_tab = tab;
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(styled_button(
                        tr(lang, "Xóa", "Delete"),
                        ButtonVariant::Ghost,
                        tokens,
                    ))
                    .clicked()
                {
                    local.confirm_delete_result = true;
                }
                if ui
                    .add(styled_button("JSON", ButtonVariant::Secondary, tokens))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("minato-ioe-results.json")
                        .save_file()
                    && let Ok(json) = serde_json::to_string_pretty(res)
                    && std::fs::write(path, json).is_ok()
                {
                    local.set_toast(tr(lang, "Đã xuất file JSON.", "Exported JSON."), false);
                }
                if ui
                    .add(styled_button("CSV", ButtonVariant::Secondary, tokens))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("minato-ioe-results.csv")
                        .save_file()
                {
                    let csv = export_result_csv(res);
                    if std::fs::write(path, csv).is_ok() {
                        local.set_toast(tr(lang, "Đã xuất file CSV.", "Exported CSV."), false);
                    }
                }
                if failed_count > 0
                    && !local.selected_provider_id.is_empty()
                    && ui
                        .add(styled_button(
                            &format!(
                                "{} ({failed_count})",
                                tr(lang, "Giải lại lỗi", "Re-run failed")
                            ),
                            ButtonVariant::Secondary,
                            tokens,
                        ))
                        .clicked()
                {
                    let c = ctrl.clone();
                    let r_clone = res.clone();
                    let pid = local.selected_provider_id.clone();
                    let mode = local.selected_analysis_mode;
                    rt.spawn(async move {
                        let _ = c.rerun_failed_items(&r_clone, &pid, mode).await;
                    });
                }
                if ui
                    .add(styled_button(
                        tr(lang, "Copy tất cả", "Copy All"),
                        ButtonVariant::Primary,
                        tokens,
                    ))
                    .clicked()
                {
                    let text = res
                        .items
                        .iter()
                        .map(|i| {
                            if !i.pairs.is_empty() {
                                let pairs_txt = i
                                    .pairs
                                    .iter()
                                    .map(|p| format!("{} -> {}", p.left, p.right))
                                    .collect::<Vec<_>>()
                                    .join(" | ");
                                format!("{}. {pairs_txt}", i.question_index + 1)
                            } else {
                                format!(
                                    "{}. {}",
                                    i.question_index + 1,
                                    i.suggested_answer_display
                                        .as_deref()
                                        .unwrap_or("[No answer]")
                                )
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(text);
                    local.set_toast(
                        tr(lang, "Đã copy toàn bộ đáp án.", "Copied all answers."),
                        false,
                    );
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr(lang, "Chế độ giải lại:", "Re-solve:"))
                    .small()
                    .color(tokens.text_secondary),
            );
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
            egui::ComboBox::from_id_salt("res_reanalyze_prov")
                .selected_text(
                    snap.config
                        .providers
                        .iter()
                        .find(|p| p.id == local.selected_provider_id)
                        .map(|p| p.name.as_str())
                        .unwrap_or("Select provider"),
                )
                .show_ui(ui, |ui| {
                    for p in &snap.config.providers {
                        ui.selectable_value(&mut local.selected_provider_id, p.id.clone(), &p.name);
                    }
                });
            if let Some(ref exam) = snap.current_exam
                && !local.selected_provider_id.is_empty()
                && ui
                    .add(styled_button(
                        tr(lang, "Giải lại toàn bộ", "Re-solve all"),
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
            {
                let c = ctrl.clone();
                let ex = exam.clone();
                let pid = local.selected_provider_id.clone();
                let mode = local.selected_analysis_mode;
                rt.spawn(async move {
                    let _ = c.start_analysis(ex, &pid, mode).await;
                });
            }
        });

        if local.confirm_delete_result {
            ui.add_space(SPACE_SM);
            accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Xác nhận xóa vĩnh viễn kết quả này?",
                            "Permanently delete this analysis result?",
                        ))
                        .color(tokens.status_warning),
                    );
                    if ui
                        .add(styled_button(
                            tr(lang, "Hủy", "Cancel"),
                            ButtonVariant::Secondary,
                            tokens,
                        ))
                        .clicked()
                    {
                        local.confirm_delete_result = false;
                    }
                    if ui
                        .add(styled_button(
                            tr(lang, "Xóa kết quả", "Confirm Delete"),
                            ButtonVariant::Danger,
                            tokens,
                        ))
                        .clicked()
                    {
                        let c = ctrl.clone();
                        let jid = res.job_id;
                        rt.spawn(async move {
                            let _ = c.delete_job(jid).await;
                        });
                        local.confirm_delete_result = false;
                    }
                });
            });
        }
    });

    ui.add_space(SPACE_SM);
    match local.result_tab {
        ResultTab::QuickBoard => {
            render_quick_board(ui, tokens, snap, local, ctrl, rt, res, failed_count)
        }
        ResultTab::Summary => render_summary_tab(ui, tokens, res, failed_count),
        ResultTab::PerQuestion => render_per_question_tab(ui, tokens, lang, local, ctrl, rt, res),
        ResultTab::Diagnostics => {
            card_frame(tokens).show(ui, |ui| {
                ui.monospace(format!("Job ID:   {}", res.job_id));
                ui.monospace(format!("Exam ID:  {}", res.exam_id));
                ui.monospace(format!("Provider: {} ({})", res.provider_name, res.model));
                ui.monospace(format!("Mode:     {}", res.mode.label_en()));
                ui.monospace(format!("Duration: {} ms", res.duration_ms));
                ui.monospace(format!("Items:    {valid_count}/{total_count} valid"));
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_quick_board(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
    res: &genio_domain::AnalysisResultRecord,
    failed_count: usize,
) {
    let lang = snap.config.app.language;
    let question_meta: HashMap<&str, (String, &'static str)> = snap
        .current_exam
        .as_ref()
        .map(|ex| {
            ex.questions
                .iter()
                .map(|q| {
                    let prompt = q.prompt.as_clean_text();
                    let display_prompt = if prompt.trim().is_empty()
                        && q.detect_mode(ex.game_type) == genio_domain::QuestionMode::SentenceSort
                        && !q.choices.is_empty()
                    {
                        q.choices
                            .iter()
                            .map(|c| c.content.as_clean_text())
                            .filter(|s| !s.trim().is_empty())
                            .collect::<Vec<_>>()
                            .join(" / ")
                    } else {
                        prompt
                    };
                    (
                        q.id.as_str(),
                        (display_prompt, q.ioe_type_label_for(ex.game_type)),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    // Search + Jump + Filter Bar
    if res.items.len() > 1 {
        raised_card_frame(tokens, tokens.border_subtle)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut local.quick_search)
                            .hint_text(tr(
                                lang,
                                "Tìm nhanh câu hỏi / đáp án...",
                                "Quick search question / answer...",
                            ))
                            .desired_width(190.0),
                    );
                    if !local.quick_search.is_empty() && ui.small_button("×").clicked() {
                        local.quick_search.clear();
                    }
                    ui.separator();
                    for item in &res.items {
                        let col = match item.validation_status {
                            ValidationStatus::Valid => tokens.status_success,
                            ValidationStatus::Missing | ValidationStatus::Invalid => {
                                tokens.status_danger
                            }
                            _ => tokens.status_warning,
                        };
                        let active = local.quick_jump_index == Some(item.question_index);
                        let chip_txt = RichText::new(format!("#{}", item.question_index + 1))
                            .small()
                            .strong()
                            .color(if active { tokens.accent_primary } else { col });
                        if ui.selectable_label(active, chip_txt).clicked() {
                            local.quick_jump_index = Some(item.question_index);
                            local.quick_filter_review_only = false;
                            local.quick_search.clear();
                        }
                    }
                    ui.separator();
                    if failed_count > 0
                        && segmented_tab(
                            ui,
                            tokens,
                            local.quick_filter_review_only,
                            &format!("{} ({failed_count})", tr(lang, "Cần xem", "Needs review")),
                        )
                        .clicked()
                    {
                        local.quick_filter_review_only = !local.quick_filter_review_only;
                    }
                    if segmented_tab(
                        ui,
                        tokens,
                        local.quick_single_column,
                        if local.quick_single_column {
                            tr(lang, "1 cột", "1 col")
                        } else {
                            tr(lang, "2 cột", "2 cols")
                        },
                    )
                    .clicked()
                    {
                        local.quick_single_column = !local.quick_single_column;
                    }
                });
            });
        ui.add_space(SPACE_SM);
    }

    let needle = local.quick_search.trim().to_ascii_lowercase();
    let visible_items: Vec<&genio_domain::ValidatedAnswerItem> = res
        .items
        .iter()
        .filter(|i| {
            if local.quick_filter_review_only
                && failed_count > 0
                && i.validation_status == ValidationStatus::Valid
            {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            let q_txt = question_meta
                .get(i.question_id.as_str())
                .map(|(p, _)| p.as_str())
                .unwrap_or("");
            let ans_txt = i.suggested_answer_display.as_deref().unwrap_or("");
            let idx_str = format!("câu {} #{}", i.question_index + 1, i.question_index + 1);
            idx_str.contains(&needle)
                || q_txt.to_ascii_lowercase().contains(&needle)
                || ans_txt.to_ascii_lowercase().contains(&needle)
                || i.explanation.to_ascii_lowercase().contains(&needle)
        })
        .collect();

    if visible_items.is_empty() {
        empty_state(
            ui,
            tokens,
            tr(lang, "Không có câu khớp từ khóa", "No matching answers"),
            tr(
                lang,
                "Thử xóa bộ lọc tìm kiếm để hiển thị lại toàn bộ đáp án.",
                "Clear the search filter to show all answers again.",
            ),
            None,
        );
        return;
    }

    let two_cols =
        !local.quick_single_column && ui.available_width() >= 860.0 && visible_items.len() > 1;
    let jump_target = local.quick_jump_index.take();
    let mut copied_toast: Option<String> = None;

    ScrollArea::vertical()
        .id_salt("quick_board_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut render_item_card =
                |ui: &mut egui::Ui, item: &genio_domain::ValidatedAnswerItem| {
                    let badge_col = match item.validation_status {
                        ValidationStatus::Valid => tokens.status_success,
                        ValidationStatus::Missing | ValidationStatus::Invalid => {
                            tokens.status_danger
                        }
                        _ => tokens.status_warning,
                    };
                    let resp = accent_bar_card(ui, tokens, badge_col, |ui| {
                        let meta = question_meta.get(item.question_id.as_str());
                        let kind_lbl = meta.map(|(_, k)| *k).unwrap_or(if !item.pairs.is_empty() {
                            "Bài nối cặp"
                        } else {
                            ""
                        });
                        ui.horizontal_wrapped(|ui| {
                            status_badge(
                                ui,
                                &format!("{} {}", tr(lang, "Câu", "Q"), item.question_index + 1),
                                tokens.accent_primary,
                            );
                            if !kind_lbl.is_empty() {
                                type_badge(ui, kind_lbl, tokens);
                            }
                            status_badge(ui, item.validation_status.as_str(), badge_col);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(tr(lang, "Copy", "Copy"))
                                        .on_hover_text(tr(
                                            lang,
                                            "Copy đáp án câu này",
                                            "Copy answer",
                                        ))
                                        .clicked()
                                    {
                                        let txt = if !item.pairs.is_empty() {
                                            item.pairs
                                                .iter()
                                                .map(|p| format!("{} -> {}", p.left, p.right))
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        } else {
                                            item.suggested_answer_display
                                                .clone()
                                                .unwrap_or_default()
                                        };
                                        ui.ctx().copy_text(txt);
                                        copied_toast = Some(format!(
                                            "{} {}",
                                            tr(lang, "Đã copy Câu", "Copied Q"),
                                            item.question_index + 1
                                        ));
                                    }
                                    let rev_lbl = if item.reviewed {
                                        tr(lang, "✓ Đã xem", "✓ Reviewed")
                                    } else {
                                        tr(lang, "Đánh dấu", "Mark")
                                    };
                                    if ui.small_button(rev_lbl).clicked() {
                                        let c = ctrl.clone();
                                        let jid = res.job_id;
                                        let qid = item.question_id.clone();
                                        let next = !item.reviewed;
                                        rt.spawn(async move {
                                            let _ = c.mark_item_reviewed(jid, &qid, next).await;
                                        });
                                    }
                                },
                            );
                        });

                        if let Some((q_prompt, _)) = meta
                            && !q_prompt.trim().is_empty()
                        {
                            ui.add_space(6.0);
                            rich_question_label(ui, tokens, q_prompt, 13.5);
                        }

                        ui.add_space(8.0);
                        if !item.pairs.is_empty() {
                            for (p_idx, pair) in item.pairs.iter().enumerate() {
                                if pair_arrow_row(ui, tokens, p_idx, &pair.left, &pair.right) {
                                    ui.ctx()
                                        .copy_text(format!("{} -> {}", pair.left, pair.right));
                                    copied_toast = Some(
                                        tr(lang, "Đã copy cặp nối.", "Copied pair.").to_string(),
                                    );
                                }
                            }
                        } else {
                            let ans_txt = item
                                .suggested_answer_display
                                .as_deref()
                                .unwrap_or("[Chưa có đáp án]");
                            answer_pill(ui, ans_txt, badge_col);
                        }

                        if !item.explanation.trim().is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(&item.explanation)
                                    .small()
                                    .color(tokens.text_secondary),
                            );
                        }
                        for w in &item.warnings {
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(format!("! {w}"))
                                    .small()
                                    .color(tokens.status_warning),
                            );
                        }
                    });
                    if jump_target == Some(item.question_index) {
                        resp.scroll_to_me(Some(egui::Align::TOP));
                    }
                };

            if two_cols {
                for pair in visible_items.chunks(2) {
                    ui.columns(2, |cols| {
                        render_item_card(&mut cols[0], pair[0]);
                        if pair.len() > 1 {
                            render_item_card(&mut cols[1], pair[1]);
                        }
                    });
                    ui.add_space(8.0);
                }
            } else {
                for item in &visible_items {
                    render_item_card(ui, item);
                    ui.add_space(8.0);
                }
            }
        });

    if let Some(msg) = copied_toast {
        local.set_toast(msg, false);
    }
}

fn render_summary_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    res: &genio_domain::AnalysisResultRecord,
    failed_count: usize,
) {
    card_frame(tokens).show(ui, |ui| {
        let valid_n = res
            .items
            .iter()
            .filter(|i| i.validation_status == ValidationStatus::Valid)
            .count();
        ui.horizontal_wrapped(|ui| {
            status_badge(ui, &format!("Valid: {valid_n}"), tokens.status_success);
            status_badge(
                ui,
                &format!("Needs review: {failed_count}"),
                if failed_count > 0 {
                    tokens.status_warning
                } else {
                    tokens.text_secondary
                },
            );
        });
        ui.add_space(SPACE_SM);
        ScrollArea::vertical()
            .id_salt("summary_scroll")
            .max_height(420.0)
            .show(ui, |ui| {
                for item in &res.items {
                    raised_card_frame(tokens, tokens.border_subtle)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                status_badge(
                                    ui,
                                    &format!("Q{}", item.question_index + 1),
                                    tokens.accent_primary,
                                );
                                ui.label(
                                    RichText::new(
                                        item.suggested_answer_display.as_deref().unwrap_or("-"),
                                    )
                                    .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let col = match item.validation_status {
                                            ValidationStatus::Valid => tokens.status_success,
                                            ValidationStatus::Missing
                                            | ValidationStatus::Invalid => tokens.status_danger,
                                            _ => tokens.status_warning,
                                        };
                                        status_badge(ui, item.validation_status.as_str(), col);
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);
                }
            });
    });
}

fn render_per_question_tab(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    lang: genio_domain::Language,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
    res: &genio_domain::AnalysisResultRecord,
) {
    if res.items.is_empty() {
        return;
    }
    if local.selected_result_idx >= res.items.len() {
        local.selected_result_idx = 0;
    }
    let mut per_q_toast: Option<String> = None;

    ui.columns(2, |cols| {
        card_frame(tokens).show(&mut cols[0], |ui| {
            ScrollArea::vertical()
                .id_salt("per_q_list")
                .max_height(440.0)
                .show(ui, |ui| {
                    for (idx, item) in res.items.iter().enumerate() {
                        let col = match item.validation_status {
                            ValidationStatus::Valid => tokens.status_success,
                            ValidationStatus::Missing | ValidationStatus::Invalid => {
                                tokens.status_danger
                            }
                            _ => tokens.status_warning,
                        };
                        let selected = idx == local.selected_result_idx;
                        let resp = raised_card_frame(
                            tokens,
                            if selected {
                                tokens.accent_primary
                            } else {
                                tokens.border_subtle
                            },
                        )
                        .fill(if selected {
                            tokens.accent_primary.linear_multiply(0.11)
                        } else {
                            tokens.surface_2
                        })
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                status_badge(
                                    ui,
                                    &format!("#{}", item.question_index + 1),
                                    tokens.accent_primary,
                                );
                                status_badge(ui, item.validation_status.as_str(), col);
                                if item.reviewed {
                                    ui.label(
                                        RichText::new("✓").strong().color(tokens.status_success),
                                    );
                                }
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                        if resp.clicked() {
                            local.selected_result_idx = idx;
                        }
                        ui.add_space(4.0);
                    }
                });
        });

        let item = &res.items[local.selected_result_idx];
        card_frame(tokens).show(&mut cols[1], |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} #{} (ID: {})",
                        tr(lang, "Câu", "Question"),
                        item.question_index + 1,
                        item.question_id
                    ))
                    .size(16.5)
                    .strong(),
                );
                let col = match item.validation_status {
                    ValidationStatus::Valid => tokens.status_success,
                    ValidationStatus::Missing | ValidationStatus::Invalid => tokens.status_danger,
                    _ => tokens.status_warning,
                };
                status_badge(ui, item.validation_status.as_str(), col);
            });
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new(tr(lang, "Gợi ý đáp án:", "Suggested answer:"))
                    .small()
                    .strong()
                    .color(tokens.text_secondary),
            );
            ui.add_space(4.0);
            if !item.pairs.is_empty() {
                for (p_idx, pair) in item.pairs.iter().enumerate() {
                    if pair_arrow_row(ui, tokens, p_idx, &pair.left, &pair.right) {
                        ui.ctx()
                            .copy_text(format!("{} -> {}", pair.left, pair.right));
                        per_q_toast =
                            Some(tr(lang, "Đã copy cặp nối.", "Copied pair.").to_string());
                    }
                }
            } else {
                let col = match item.validation_status {
                    ValidationStatus::Valid => tokens.status_success,
                    ValidationStatus::Missing | ValidationStatus::Invalid => tokens.status_danger,
                    _ => tokens.status_warning,
                };
                answer_pill(
                    ui,
                    item.suggested_answer_display
                        .as_deref()
                        .unwrap_or("[Không có đáp án hợp lệ]"),
                    col,
                );
            }
            ui.add_space(SPACE_MD);
            ui.label(
                RichText::new(tr(lang, "Giải thích:", "Explanation:"))
                    .small()
                    .strong()
                    .color(tokens.text_secondary),
            );
            ui.add_space(3.0);
            ui.label(if item.explanation.is_empty() {
                tr(lang, "(Không có giải thích)", "(No explanation)")
            } else {
                &item.explanation
            });

            if !item.warnings.is_empty() {
                ui.add_space(SPACE_SM);
                for w in &item.warnings {
                    ui.label(
                        RichText::new(format!("! {w}"))
                            .small()
                            .color(tokens.status_warning),
                    );
                }
            }

            ui.add_space(SPACE_MD);
            ui.horizontal(|ui| {
                if ui
                    .add(styled_button(
                        if item.reviewed {
                            tr(lang, "Bỏ đánh dấu đã xem", "Unmark reviewed")
                        } else {
                            tr(lang, "✓ Đánh dấu đã xem", "✓ Mark reviewed")
                        },
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
                {
                    let c = ctrl.clone();
                    let jid = res.job_id;
                    let qid = item.question_id.clone();
                    let next = !item.reviewed;
                    rt.spawn(async move {
                        let _ = c.mark_item_reviewed(jid, &qid, next).await;
                    });
                }
                if ui
                    .add(styled_button(
                        tr(lang, "Copy đáp án", "Copy answer"),
                        ButtonVariant::Primary,
                        tokens,
                    ))
                    .clicked()
                {
                    let txt = item.suggested_answer_display.clone().unwrap_or_default();
                    ui.ctx().copy_text(txt);
                    per_q_toast = Some(tr(lang, "Đã copy đáp án.", "Copied answer.").to_string());
                }
            });
        });
    });

    if let Some(msg) = per_q_toast {
        local.set_toast(msg, false);
    }
}
