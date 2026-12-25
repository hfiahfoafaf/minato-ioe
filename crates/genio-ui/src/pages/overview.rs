use std::sync::Arc;

use chrono::Local;
use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::{AppLifecycleState, AuthMode, CaptureState, ErrorAction, JobState};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, card_frame, raised_card_frame, status_badge, styled_button,
};
use crate::state::{NavPage, ResultTab, ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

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
            // Page heading & concise status line
            ui.label(
                RichText::new(tr(lang, "Tổng quan", "Overview"))
                    .size(21.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(2.0);
            let subtitle = match snap.lifecycle {
                AppLifecycleState::Ready => tr(
                    lang,
                    "Hệ thống sẵn sàng. Bắt đầu lắng nghe trình duyệt hoặc nhập đề JSON.",
                    "System ready. Start browser capture or import an exam JSON.",
                ),
                AppLifecycleState::SecretsUnavailable => tr(
                    lang,
                    "Kho lưu khóa bảo mật (Secret Service / Keyring) đang bị khóa hoặc chưa khởi chạy.",
                    "Secure key storage (Secret Service / Keyring) is locked or unavailable.",
                ),
                AppLifecycleState::Degraded => tr(
                    lang,
                    "Chưa cấu hình khóa API cho AI Provider. Bạn vẫn có thể Import JSON offline.",
                    "No AI provider key configured yet. Offline JSON import remains available.",
                ),
                _ => tr(lang, "Đang khởi tạo Minato IOE...", "Initializing Minato IOE..."),
            };
            ui.label(RichText::new(subtitle).color(tokens.text_secondary));
            ui.add_space(SPACE_MD);

            // Recoverable Secret Service banner (no plaintext fallback, explicit retry)
            if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
                raised_card_frame(tokens, tokens.status_danger).show(ui, |ui| {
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

            // Primary 2-column workspace summary (Capture/Task + Provider Health)
            let render_capture_card = |ui: &mut egui::Ui, local: &mut UiLocalState| {
                card_frame(tokens).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Thu thập & Tác vụ", "Capture & Active Task"))
                                .size(15.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (badge_txt, badge_col) = match &snap.capture_state {
                                CaptureState::Listening | CaptureState::PayloadReceived => (
                                    tr(lang, "Đang lắng nghe", "Listening"),
                                    tokens.status_success,
                                ),
                                CaptureState::Failed(_) => {
                                    (tr(lang, "Lỗi CDP", "CDP Error"), tokens.status_danger)
                                }
                                _ => (tr(lang, "Chờ lệnh", "Idle"), tokens.text_secondary),
                            };
                            status_badge(ui, badge_txt, badge_col);
                        });
                    });
                    ui.add_space(SPACE_SM);

                    if let CaptureState::Failed(ref msg) = snap.capture_state {
                        ui.label(RichText::new(msg).color(tokens.status_danger));
                    } else if snap.discovered_browsers.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Chưa phát hiện Firefox/Chromium/Chrome/Edge/Brave/Vivaldi/Opera. Dùng Import JSON hoặc chỉ định đường dẫn ở trang Capture.",
                                "No Firefox/Chromium/Chrome/Edge/Brave/Vivaldi/Opera detected. Use Import JSON or pick a browser path in Capture.",
                            ))
                            .color(tokens.text_secondary),
                        );
                    } else {
                        let first_name = &snap.discovered_browsers[0].display_name;
                        ui.label(
                            RichText::new(format!(
                                "{}: {} ({} {})",
                                tr(lang, "Trình duyệt sẵn sàng", "Ready browser"),
                                first_name,
                                snap.discovered_browsers.len(),
                                tr(lang, "phát hiện", "detected")
                            ))
                            .color(tokens.text_secondary),
                        );
                    }

                    ui.add_space(SPACE_MD);
                    ui.horizontal_wrapped(|ui| {
                        let is_listening = snap.active_capture_session_id.is_some();
                        if is_listening {
                            if ui
                                .add(styled_button(
                                    tr(lang, "Dừng lắng nghe", "Stop Capture"),
                                    ButtonVariant::Secondary,
                                    tokens,
                                ))
                                .clicked()
                            {
                                let c = ctrl.clone();
                                rt.spawn(async move {
                                    c.stop_browser_capture().await;
                                });
                            }
                        } else if !snap.discovered_browsers.is_empty()
                            && ui
                                .add(styled_button(
                                    tr(lang, "Bắt đầu lắng nghe", "Start Capture"),
                                    ButtonVariant::Primary,
                                    tokens,
                                ))
                                .clicked()
                        {
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                let _ = c.start_browser_capture().await;
                            });
                            local.current_page = NavPage::Capture;
                        }

                        if snap.current_result.is_some()
                            && ui
                                .add(styled_button(
                                    tr(lang, "Mở bảng đáp án", "Open Answers"),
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
                });
            };

            let render_provider_card = |ui: &mut egui::Ui, local: &mut UiLocalState| {
                card_frame(tokens).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Trạng thái AI Provider", "AI Provider Health"))
                                .size(15.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}/{} active",
                                    snap.active_jobs.len(),
                                    snap.queue_capacity
                                ))
                                .small()
                                .color(tokens.text_secondary),
                            );
                        });
                    });
                    ui.add_space(SPACE_SM);

                    let def = snap
                        .config
                        .providers
                        .iter()
                        .find(|p| p.is_default)
                        .or_else(|| snap.config.providers.first());
                    if let Some(p) = def {
                        let has_key =
                            p.auth_mode == AuthMode::None || snap.secret_present.contains(&p.id);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&p.name).strong());
                            ui.label(
                                RichText::new(format!("({})", p.model))
                                    .color(tokens.text_secondary),
                            );
                            if has_key {
                                status_badge(
                                    ui,
                                    tr(lang, "Đã có key", "Key ready"),
                                    tokens.status_success,
                                );
                            } else {
                                status_badge(
                                    ui,
                                    tr(lang, "Thiếu key", "Key missing"),
                                    tokens.status_warning,
                                );
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Chưa có AI Provider nào được cấu hình.",
                                "No AI provider configured yet.",
                            ))
                            .color(tokens.status_warning),
                        );
                    }

                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(format!(
                            "{}: {} • {} {}",
                            tr(lang, "Kho khóa", "Vault"),
                            snap.secrets_backend_label,
                            snap.history.len(),
                            tr(lang, "bài gần đây", "recent records")
                        ))
                        .small()
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    if ui
                        .add(styled_button(
                            tr(lang, "Quản lý AI Providers", "Manage Providers"),
                            ButtonVariant::Secondary,
                            tokens,
                        ))
                        .clicked()
                    {
                        local.current_page = NavPage::Providers;
                    }
                });
            };

            if ui.available_width() < 760.0 {
                render_capture_card(ui, local);
                ui.add_space(SPACE_MD);
                render_provider_card(ui, local);
            } else {
                ui.columns(2, |cols| {
                    render_capture_card(&mut cols[0], local);
                    render_provider_card(&mut cols[1], local);
                });
            }

            ui.add_space(SPACE_MD);

            // Recent activity
            card_frame(tokens).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr(lang, "Hoạt động gần đây", "Recent Activity"))
                            .size(15.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !snap.history.is_empty()
                            && ui
                                .add(styled_button(
                                    tr(lang, "Xem tất cả", "View all"),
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
                            "Chưa có phiên phân tích nào. Bạn có thể kéo-thả file JSON vào cửa sổ, Import JSON, hoặc kết nối trình duyệt.",
                            "No activity yet. Drag-drop a JSON file onto this window, import JSON, or connect a browser.",
                        ))
                        .color(tokens.text_secondary),
                    );
                } else {
                    for job in snap.history.iter().take(6) {
                        ui.horizontal_wrapped(|ui| {
                            let local_dt = job.created_at.with_timezone(&Local);
                            ui.monospace(local_dt.format("%H:%M").to_string());
                            ui.label(
                                RichText::new(job.exam_title.as_deref().unwrap_or("Untitled exam"))
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(&job.provider_name).color(tokens.text_secondary),
                            );
                            let color = match job.state {
                                JobState::Completed => tokens.status_success,
                                JobState::NeedsReview => tokens.status_warning,
                                JobState::Failed | JobState::Interrupted => tokens.status_danger,
                                _ => tokens.accent_primary,
                            };
                            status_badge(ui, job.state.as_str(), color);
                            if ui.small_button(tr(lang, "Mở", "Open")).clicked() {
                                let c = ctrl.clone();
                                let jid = job.job_id;
                                rt.spawn(async move {
                                    let _ = c.load_result_into_view(jid).await;
                                });
                                local.current_page = NavPage::Results;
                            }
                        });
                        ui.separator();
                    }
                }
            });

            if !snap.notifications.is_empty() {
                ui.add_space(SPACE_MD);
                card_frame(tokens).show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(lang, "Thông báo gần đây", "Recent Notifications"))
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    for n in snap.notifications.iter().take(4) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("[{}]", n.title)).strong());
                            ui.label(&n.message);
                            if n.action != ErrorAction::None
                                && ui.small_button(tr(lang, "Mở", "Open")).clicked()
                            {
                                clicked_action = Some(n.action);
                            }
                        });
                    }
                });
            }
        });

    clicked_action
}
