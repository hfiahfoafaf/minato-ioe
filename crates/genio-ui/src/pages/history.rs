use std::sync::Arc;

use chrono::Local;
use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::JobState;
use genio_storage::HistoryQuery;
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, empty_state, page_header, raised_card_frame,
    segmented_tab, status_badge, styled_button,
};
use crate::state::{NavPage, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

fn trigger_history_query(
    local: &UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
    page_size: usize,
) {
    let c = ctrl.clone();
    let q = HistoryQuery {
        search: local.history_search.clone(),
        state_filter: local.history_state_filter,
        provider_filter: if local.history_provider_filter.is_empty() {
            None
        } else {
            Some(local.history_provider_filter.clone())
        },
        newest_first: local.history_newest_first,
        limit: page_size,
        offset: local.history_page * page_size,
    };
    rt.spawn(async move {
        let _ = c.refresh_history(q).await;
    });
}

pub fn render_history(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;
    let page_size = if snap.config.app.low_resource_mode {
        20
    } else {
        50
    };

    page_header(
        ui,
        tokens,
        tr(lang, "Lịch sử phân tích", "History"),
        tr(
            lang,
            "Tra cứu, mở lại hoặc dọn dẹp các phiên giải đề lưu cục bộ trong SQLite.",
            "Browse, reopen, or clean up locally stored SQLite analysis runs.",
        ),
    );
    ui.add_space(SPACE_MD);

    // Filter Toolbar Card
    card_frame(tokens)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut local.history_search)
                        .hint_text(tr(lang, "Tìm tiêu đề / ID...", "Search title / ID..."))
                        .desired_width(180.0),
                );

                for (opt, lbl) in [
                    (None, tr(lang, "Tất cả", "All")),
                    (Some(JobState::Completed), tr(lang, "Hoàn tất", "Completed")),
                    (Some(JobState::NeedsReview), tr(lang, "Cần xem", "Review")),
                    (Some(JobState::Failed), tr(lang, "Lỗi", "Failed")),
                ] {
                    if segmented_tab(ui, tokens, local.history_state_filter == opt, lbl).clicked() {
                        local.history_state_filter = opt;
                        local.history_page = 0;
                        trigger_history_query(local, ctrl, rt, page_size);
                    }
                }

                if segmented_tab(
                    ui,
                    tokens,
                    local.history_newest_first,
                    if local.history_newest_first {
                        tr(lang, "Mới nhất ↓", "Newest ↓")
                    } else {
                        tr(lang, "Cũ nhất ↑", "Oldest ↑")
                    },
                )
                .clicked()
                {
                    local.history_newest_first = !local.history_newest_first;
                    local.history_page = 0;
                    trigger_history_query(local, ctrl, rt, page_size);
                }

                if ui
                    .add(styled_button(
                        tr(lang, "Tìm", "Apply"),
                        ButtonVariant::Primary,
                        tokens,
                    ))
                    .clicked()
                {
                    local.history_page = 0;
                    trigger_history_query(local, ctrl, rt, page_size);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !snap.history.is_empty()
                        && ui
                            .add(styled_button(
                                tr(lang, "Xóa tất cả", "Clear all"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                    {
                        local.confirm_clear_history = true;
                    }
                    if !local.history_selected.is_empty()
                        && ui
                            .add(styled_button(
                                &format!(
                                    "{} ({})",
                                    tr(lang, "Xóa đã chọn", "Delete selected"),
                                    local.history_selected.len()
                                ),
                                ButtonVariant::Danger,
                                tokens,
                            ))
                            .clicked()
                    {
                        let c = ctrl.clone();
                        let ids: Vec<Uuid> = local.history_selected.drain().collect();
                        rt.spawn(async move {
                            let _ = c.delete_jobs_batch(ids).await;
                        });
                    }
                });
            });
        });

    if local.confirm_clear_history {
        ui.add_space(SPACE_SM);
        accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
            ui.label(
                RichText::new(format!(
                    "{} ({} {})",
                    tr(
                        lang,
                        "Xác nhận xóa vĩnh viễn toàn bộ lịch sử phân tích?",
                        "Permanently clear all analysis history?"
                    ),
                    snap.history.len(),
                    tr(
                        lang,
                        "bản ghi trên trang hiện tại",
                        "records on current page"
                    )
                ))
                .color(tokens.status_warning),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(styled_button(
                        tr(lang, "Hủy", "Cancel"),
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
                {
                    local.confirm_clear_history = false;
                }
                if ui
                    .add(styled_button(
                        tr(lang, "Xác nhận xóa tất cả", "Confirm Clear All"),
                        ButtonVariant::Danger,
                        tokens,
                    ))
                    .clicked()
                {
                    let c = ctrl.clone();
                    rt.spawn(async move {
                        let _ = c.clear_history().await;
                    });
                    local.history_page = 0;
                    local.confirm_clear_history = false;
                }
            });
        });
    }

    ui.add_space(SPACE_SM);
    if snap.history.is_empty() && local.history_page == 0 {
        empty_state(
            ui,
            tokens,
            tr(lang, "Lịch sử trống", "History is empty"),
            tr(
                lang,
                "Các bài thi đã phân tích sẽ được lưu cục bộ trong SQLite và hiển thị tại đây.",
                "Completed analysis runs are stored locally in SQLite and listed here.",
            ),
            None,
        );
        return;
    }

    let scroll_h = (ui.available_height() - 68.0).clamp(240.0, 540.0);
    card_frame(tokens).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt("history_rows_scroll")
            .max_height(scroll_h)
            .show(ui, |ui| {
                for job in &snap.history {
                    let col = match job.state {
                        JobState::Completed => tokens.status_success,
                        JobState::NeedsReview => tokens.status_warning,
                        JobState::Failed | JobState::Interrupted => tokens.status_danger,
                        _ => tokens.accent_primary,
                    };
                    raised_card_frame(tokens, tokens.border_subtle)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let mut sel = local.history_selected.contains(&job.job_id);
                                if ui.checkbox(&mut sel, "").changed() {
                                    if sel {
                                        local.history_selected.insert(job.job_id);
                                    } else {
                                        local.history_selected.remove(&job.job_id);
                                    }
                                }
                                ui.label(
                                    RichText::new(
                                        job.created_at
                                            .with_timezone(&Local)
                                            .format("%d/%m %H:%M")
                                            .to_string(),
                                    )
                                    .monospace()
                                    .small()
                                    .color(tokens.text_disabled),
                                );
                                ui.label(
                                    RichText::new(job.exam_title.as_deref().unwrap_or("Untitled"))
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(&job.provider_name)
                                        .small()
                                        .color(tokens.text_secondary),
                                );
                                status_badge(ui, job.state.as_str(), col);
                                if let Some(ms) = job.duration_ms {
                                    ui.label(
                                        RichText::new(format!("{ms} ms"))
                                            .small()
                                            .color(tokens.text_disabled),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(styled_button(
                                                tr(lang, "Xóa", "Delete"),
                                                ButtonVariant::Ghost,
                                                tokens,
                                            ))
                                            .clicked()
                                        {
                                            let c = ctrl.clone();
                                            let jid = job.job_id;
                                            rt.spawn(async move {
                                                let _ = c.delete_job(jid).await;
                                            });
                                        }
                                        if ui
                                            .add(styled_button(
                                                tr(lang, "Mở đáp án", "Open"),
                                                ButtonVariant::Secondary,
                                                tokens,
                                            ))
                                            .clicked()
                                        {
                                            let c = ctrl.clone();
                                            let jid = job.job_id;
                                            rt.spawn(async move {
                                                let _ = c.load_result_into_view(jid).await;
                                            });
                                            local.current_page = NavPage::Results;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(5.0);
                }
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    local.history_page > 0,
                    styled_button(
                        tr(lang, "← Trang trước", "← Previous"),
                        ButtonVariant::Secondary,
                        tokens,
                    ),
                )
                .clicked()
            {
                local.history_page = local.history_page.saturating_sub(1);
                trigger_history_query(local, ctrl, rt, page_size);
            }
            ui.label(
                RichText::new(format!(
                    "{} {} ({} / {})",
                    tr(lang, "Trang", "Page"),
                    local.history_page + 1,
                    snap.history.len(),
                    page_size
                ))
                .small()
                .color(tokens.text_secondary),
            );
            let has_next = snap.history.len() >= page_size;
            if ui
                .add_enabled(
                    has_next,
                    styled_button(
                        tr(lang, "Trang sau →", "Next →"),
                        ButtonVariant::Secondary,
                        tokens,
                    ),
                )
                .clicked()
            {
                local.history_page += 1;
                trigger_history_query(local, ctrl, rt, page_size);
            }
        });
    });
}
