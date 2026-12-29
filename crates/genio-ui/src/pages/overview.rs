use std::sync::Arc;

use chrono::Local;
use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::{
    AppLifecycleState, AuthMode, CaptureState, ErrorAction, JobState, ValidationStatus,
};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, kpi_tile, page_header, raised_card_frame,
    status_badge, styled_button,
};
use crate::state::{NavPage, ResultTab, ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_LG, SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_overview(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) -> Option<ErrorAction> {
    let lang = snap.config.app.language;
    let mut clicked_action = None;

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let subtitle = match snap.lifecycle {
                AppLifecycleState::Ready => tr(
                    lang,
                    "Hệ thống sẵn sàng — mở bài thi IOE trên trình duyệt để tự động bắt đề & giải AI.",
                    "System ready — open an IOE exam in your browser to capture & solve automatically.",
                ),
                AppLifecycleState::SecretsUnavailable => tr(
                    lang,
                    "Kho lưu khóa bảo mật (Keyring) đang bị khóa hoặc chưa khởi chạy.",
                    "Secure key storage (Secret Service / Keyring) is locked or unavailable.",
                ),
                AppLifecycleState::Degraded => tr(
                    lang,
                    "Chưa có khóa API cho AI Provider. Cấu hình Gemini key để tự động giải IOE.",
                    "No AI provider key configured yet. Add a Gemini key to enable AI solving.",
                ),
                _ => tr(lang, "Đang khởi tạo Minato IOE...", "Initializing Minato IOE..."),
            };

            page_header(ui, tokens, tr(lang, "Tổng quan", "Overview"), subtitle);
            ui.add_space(SPACE_MD);

            // Recoverable Secret Service banner
            if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
                accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        status_badge(
                            ui,
                            tr(lang, "Keyring bị khóa", "Keyring Unavailable"),
                            tokens.status_danger,
                        );
                        ui.label(
                            RichText::new(
                                snap.secrets_unavailable_reason
                                    .as_deref()
                                    .unwrap_or("Secret Service unavailable"),
                            )
                            .color(tokens.text_primary),
                        );
                    });
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(styled_button(
                                tr(lang, "Thử kết nối lại Keyring", "Retry Secret Service"),
                                ButtonVariant::Primary,
                                tokens,
                            ))
                            .clicked()
                        {
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                let _ = c.retry_secret_store().await;
                            });
                            local.push_toast(
                                ToastLevel::Info,
                                tr(lang, "Đang kiểm tra lại Keyring...", "Probing Keyring..."),
                            );
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Mở Diagnostics", "Open Diagnostics"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.current_page = NavPage::Logs;
                        }
                    });
                });
                ui.add_space(SPACE_MD);
            }

            // Hero Quick-Action Command Strip
            let is_listening = snap.active_capture_session_id.is_some();
            let has_browser = !snap.discovered_browsers.is_empty()
                || snap
                    .config
                    .capture
                    .custom_browser_path
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());

            accent_bar_card(
                ui,
                tokens,
                if is_listening {
                    tokens.status_success
                } else {
                    tokens.accent_primary
                },
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Trung tâm điều khiển nhanh",
                                        "Quick Command Center",
                                    ))
                                    .size(15.5)
                                    .strong()
                                    .color(tokens.text_primary),
                                );
                                if is_listening {
                                    status_badge(
                                        ui,
                                        tr(lang, "● Đang lắng nghe IOE", "● Listening IOE"),
                                        tokens.status_success,
                                    );
                                }
                            });
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Mở trình duyệt lắng nghe tự động, đăng nhập Google/IOE 1 lần hoặc kéo-thả file JSON bất kỳ vào cửa sổ.",
                                    "Start automatic browser capture, sign in to Google/IOE once, or drag-drop a JSON file anywhere.",
                                ))
                                .small()
                                .color(tokens.text_secondary),
                            );
                        });
                    });
                    ui.add_space(SPACE_MD);
                    ui.horizontal_wrapped(|ui| {
                        if is_listening {
                            if ui
                                .add(styled_button(
                                    tr(lang, "Dừng lắng nghe", "Stop Capture"),
                                    ButtonVariant::Danger,
                                    tokens,
                                ))
                                .clicked()
                            {
                                let c = ctrl.clone();
                                rt.spawn(async move {
                                    c.stop_browser_capture().await;
                                });
                            }
                        } else if ui
                            .add_enabled(
                                has_browser,
                                styled_button(
                                    tr(lang, "▶ Bắt đầu lắng nghe", "▶ Start Capture"),
                                    ButtonVariant::Primary,
                                    tokens,
                                ),
                            )
                            .clicked()
                        {
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                let _ = c.start_browser_capture().await;
                            });
                            local.current_page = NavPage::Capture;
                        }

                        if ui
                            .add_enabled(
                                has_browser,
                                styled_button(
                                    tr(lang, "Đăng nhập Google / IOE", "Sign in Google / IOE"),
                                    ButtonVariant::Secondary,
                                    tokens,
                                ),
                            )
                            .clicked()
                        {
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                if let Err(e) = c.open_browser_login_window().await {
                                    c.push_notification(
                                        genio_domain::NotificationLevel::Error,
                                        "Browser Login",
                                        &e.details().user_message,
                                        ErrorAction::OpenCapture,
                                    );
                                }
                            });
                        }

                        if snap.current_result.is_some()
                            && ui
                                .add(styled_button(
                                    tr(lang, "◆ Mở Bảng đáp án", "◆ Open Answers"),
                                    ButtonVariant::Secondary,
                                    tokens,
                                ))
                                .clicked()
                        {
                            local.current_page = NavPage::Results;
                            local.result_tab = ResultTab::QuickBoard;
                        }

                        if ui
                            .add(styled_button(
                                tr(lang, "Import JSON", "Import JSON"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.current_page = NavPage::Capture;
                        }
                    });
                },
            );

            ui.add_space(SPACE_MD);

            // 4-Tile KPI Metrics Grid
            let browser_val = snap
                .discovered_browsers
                .first()
                .map(|b| b.display_name.clone())
                .unwrap_or_else(|| tr(lang, "Chưa thấy", "Not found").to_string());
            let browser_det = match &snap.capture_state {
                CaptureState::Listening | CaptureState::PayloadReceived => {
                    tr(lang, "Đang lắng nghe tự động", "Listening live").to_string()
                }
                CaptureState::Failed(_) => tr(lang, "Cần kiểm tra kết nối", "Needs attention").to_string(),
                _ => snap
                    .discovered_browsers
                    .first()
                    .map(|b| b.protocol.label().to_string())
                    .unwrap_or_else(|| tr(lang, "Dùng Import JSON", "Use Import JSON").to_string()),
            };
            let browser_col = match &snap.capture_state {
                CaptureState::Listening | CaptureState::PayloadReceived => tokens.status_success,
                CaptureState::Failed(_) => tokens.status_danger,
                _ => tokens.accent_primary,
            };

            let def_prof = snap
                .config
                .providers
                .iter()
                .find(|p| p.is_default)
                .or_else(|| snap.config.providers.first());
            let (ai_val, ai_det, ai_col) = if let Some(p) = def_prof {
                let has_key = p.auth_mode == AuthMode::None || snap.secret_present.contains(&p.id);
                (
                    p.model.clone(),
                    if has_key {
                        format!("{} · {}", p.name, tr(lang, "Key sẵn sàng", "Key ready"))
                    } else {
                        format!("{} · {}", p.name, tr(lang, "Thiếu API key", "Key missing"))
                    },
                    if has_key {
                        tokens.status_success
                    } else {
                        tokens.status_warning
                    },
                )
            } else {
                (
                    tr(lang, "Chưa cấu hình", "Not set").to_string(),
                    tr(lang, "Vào mục AI Providers", "Configure in AI Providers").to_string(),
                    tokens.status_warning,
                )
            };

            let (exam_val, exam_det, exam_col) = if let Some(ref res) = snap.current_result {
                let ok_n = res
                    .items
                    .iter()
                    .filter(|i| i.validation_status == ValidationStatus::Valid)
                    .count();
                (
                    format!("{ok_n}/{} {}", res.items.len(), tr(lang, "hợp lệ", "valid")),
                    format!("{} ms · {}", res.duration_ms, res.model),
                    if res.needs_review {
                        tokens.status_warning
                    } else {
                        tokens.status_success
                    },
                )
            } else if let Some(ref ex) = snap.current_exam {
                (
                    format!("{} {}", ex.questions.len(), tr(lang, "câu hỏi", "questions")),
                    if ex.shared_context_text().is_some() {
                        tr(lang, "Có bài đọc chung", "Has shared passage").to_string()
                    } else {
                        ex.title
                            .clone()
                            .unwrap_or_else(|| "IOE Exam".to_string())
                    },
                    tokens.accent_primary,
                )
            } else {
                (
                    tr(lang, "Trống", "Empty").to_string(),
                    tr(lang, "Chưa bắt đề nào", "No exam loaded yet").to_string(),
                    tokens.text_secondary,
                )
            };

            let hist_val = format!("{} {}", snap.history.len(), tr(lang, "phiên", "runs"));
            let hist_det = format!(
                "{} · {}/{} active",
                snap.secrets_backend_label,
                snap.active_jobs.len(),
                snap.queue_capacity
            );

            let avail_w = ui.available_width();
            if avail_w >= 860.0 {
                ui.columns(4, |cols| {
                    kpi_tile(
                        &mut cols[0],
                        tokens,
                        "◎",
                        tr(lang, "Trình duyệt", "Browser"),
                        &browser_val,
                        &browser_det,
                        browser_col,
                    );
                    kpi_tile(
                        &mut cols[1],
                        tokens,
                        "◉",
                        tr(lang, "Mô hình AI", "AI Model"),
                        &ai_val,
                        &ai_det,
                        ai_col,
                    );
                    kpi_tile(
                        &mut cols[2],
                        tokens,
                        "◆",
                        tr(lang, "Đề hiện tại", "Current Exam"),
                        &exam_val,
                        &exam_det,
                        exam_col,
                    );
                    kpi_tile(
                        &mut cols[3],
                        tokens,
                        "◷",
                        tr(lang, "Lịch sử cục bộ", "Local Archive"),
                        &hist_val,
                        &hist_det,
                        tokens.accent_secondary,
                    );
                });
            } else {
                ui.columns(2, |cols| {
                    kpi_tile(
                        &mut cols[0],
                        tokens,
                        "◎",
                        tr(lang, "Trình duyệt", "Browser"),
                        &browser_val,
                        &browser_det,
                        browser_col,
                    );
                    kpi_tile(
                        &mut cols[1],
                        tokens,
                        "◉",
                        tr(lang, "Mô hình AI", "AI Model"),
                        &ai_val,
                        &ai_det,
                        ai_col,
                    );
                });
                ui.add_space(SPACE_SM);
                ui.columns(2, |cols| {
                    kpi_tile(
                        &mut cols[0],
                        tokens,
                        "◆",
                        tr(lang, "Đề hiện tại", "Current Exam"),
                        &exam_val,
                        &exam_det,
                        exam_col,
                    );
                    kpi_tile(
                        &mut cols[1],
                        tokens,
                        "◷",
                        tr(lang, "Lịch sử cục bộ", "Local Archive"),
                        &hist_val,
                        &hist_det,
                        tokens.accent_secondary,
                    );
                });
            }

            // Quick 3-step onboarding card when API key is missing
            let api_ready = snap.config.providers.iter().any(|p| {
                p.enabled && (p.auth_mode == AuthMode::None || snap.secret_present.contains(&p.id))
            });
            if !api_ready {
                ui.add_space(SPACE_MD);
                accent_bar_card(ui, tokens, tokens.status_warning, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Thiết lập nhanh 3 bước",
                                "Quick 3-Step Setup",
                            ))
                            .size(15.0)
                            .strong(),
                        );
                        status_badge(
                            ui,
                            tr(lang, "Cần nhập API Key", "API Key Required"),
                            tokens.status_warning,
                        );
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "1. Vào AI Providers → chọn + Gemini (khuyên dùng gemini-3.1-flash-lite hoặc gemini-3.5-flash-lite) rồi bấm Dán API Key.\n2. Bấm Đăng nhập Google / IOE (1 lần) để đăng nhập tài khoản học sinh và lưu phiên.\n3. Bấm Bắt đầu lắng nghe và vào vòng thi IOE — popup đáp án sẽ tự động hiện ngay góc phải.",
                            "1. Open AI Providers -> add Gemini (recommended: gemini-3.1-flash-lite) and paste your API key.\n2. Click Sign in Google / IOE once to save your browser session.\n3. Start Capture and enter an IOE round — the floating answer popup appears automatically.",
                        ))
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    if ui
                        .add(styled_button(
                            tr(lang, "Mở AI Providers ngay", "Open AI Providers"),
                            ButtonVariant::Primary,
                            tokens,
                        ))
                        .clicked()
                    {
                        local.current_page = NavPage::Providers;
                    }
                });
            }

            ui.add_space(SPACE_LG);

            // Bottom Workspace: Recent Activity + Notifications
            let render_recent = |ui: &mut egui::Ui, local: &mut UiLocalState| {
                card_frame(tokens).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Bài thi gần đây", "Recent Exams"))
                                .size(15.5)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !snap.history.is_empty()
                                && ui
                                    .add(styled_button(
                                        tr(lang, "Xem tất cả →", "View all →"),
                                        ButtonVariant::Ghost,
                                        tokens,
                                    ))
                                    .clicked()
                            {
                                local.current_page = NavPage::History;
                            }
                        });
                    });
                    ui.add_space(SPACE_SM);

                    if snap.history.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Chưa có phiên phân tích nào. Kéo-thả file JSON vào cửa sổ hoặc bật lắng nghe trình duyệt để bắt đầu.",
                                "No activity yet. Drag-drop a JSON file or start browser capture to begin.",
                            ))
                            .color(tokens.text_secondary),
                        );
                    } else {
                        for job in snap.history.iter().take(6) {
                            raised_card_frame(tokens, tokens.border_subtle)
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        let local_dt = job.created_at.with_timezone(&Local);
                                        ui.label(
                                            RichText::new(local_dt.format("%H:%M").to_string())
                                                .monospace()
                                                .small()
                                                .color(tokens.text_disabled),
                                        );
                                        ui.label(
                                            RichText::new(
                                                job.exam_title
                                                    .as_deref()
                                                    .unwrap_or("Untitled exam"),
                                            )
                                            .strong(),
                                        );
                                        let color = match job.state {
                                            JobState::Completed => tokens.status_success,
                                            JobState::NeedsReview => tokens.status_warning,
                                            JobState::Failed | JobState::Interrupted => {
                                                tokens.status_danger
                                            }
                                            _ => tokens.accent_primary,
                                        };
                                        status_badge(ui, job.state.as_str(), color);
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
                                                        tr(lang, "Mở", "Open"),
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
                    }
                });
            };

            let mut render_notifs = |ui: &mut egui::Ui| {
                card_frame(tokens).show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "Thông báo hệ thống", "System Notifications"))
                            .size(15.5)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    if snap.notifications.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Mọi tiến trình đang hoạt động ổn định, không có cảnh báo mới.",
                                "All services running smoothly with no pending alerts.",
                            ))
                            .color(tokens.text_secondary),
                        );
                    } else {
                        for n in snap.notifications.iter().take(5) {
                            let col = match n.level {
                                genio_domain::NotificationLevel::Success => tokens.status_success,
                                genio_domain::NotificationLevel::Warning => tokens.status_warning,
                                genio_domain::NotificationLevel::Error => tokens.status_danger,
                                genio_domain::NotificationLevel::Info => tokens.accent_primary,
                            };
                            raised_card_frame(tokens, col.linear_multiply(0.45))
                                .inner_margin(egui::Margin::symmetric(11, 8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        status_badge(ui, &n.title, col);
                                        ui.label(
                                            RichText::new(&n.message)
                                                .small()
                                                .color(tokens.text_primary),
                                        );
                                        if n.action != ErrorAction::None
                                            && ui.small_button(tr(lang, "Mở", "Open")).clicked()
                                        {
                                            clicked_action = Some(n.action);
                                        }
                                    });
                                });
                            ui.add_space(5.0);
                        }
                    }
                });
            };

            if avail_w < 840.0 {
                render_recent(ui, local);
                ui.add_space(SPACE_MD);
                render_notifs(ui);
            } else {
                ui.columns(2, |cols| {
                    render_recent(&mut cols[0], local);
                    render_notifs(&mut cols[1]);
                });
            }
        });

    clicked_action
}
