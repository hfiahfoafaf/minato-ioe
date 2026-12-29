use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot, read_clipboard_text};
use genio_domain::{CaptureSource, CaptureState, ErrorAction};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, page_header, raised_card_frame, segmented_tab,
    status_badge, styled_button, toggle_switch,
};
use crate::state::{NavPage, ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_capture(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;

    if local.custom_browser_input.is_empty()
        && let Some(ref existing) = snap.config.capture.custom_browser_path
    {
        local.custom_browser_input = existing.clone();
    }

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    page_header(
                        ui,
                        tokens,
                        tr(lang, "Thu thập & Import JSON", "Capture & Import JSON"),
                        tr(
                            lang,
                            "Kết nối Firefox (WebDriver BiDi) hoặc Chrome/Edge/Brave (CDP) qua loopback 127.0.0.1 — hoặc nhập JSON thủ công.",
                            "Connect Firefox (WebDriver BiDi) or Chromium browsers (CDP) over loopback 127.0.0.1 — or import JSON offline.",
                        ),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if snap.current_exam.is_some() {
                        if ui
                            .add(styled_button(
                                tr(lang, "Xóa đề", "Clear exam"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            ctrl.clear_current_exam();
                            local.show_last_capture_modal = false;
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Xem đề hiện tại", "Inspect exam"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.show_last_capture_modal = !local.show_last_capture_modal;
                        }
                    }
                });
            });
            ui.add_space(SPACE_MD);

            if local.show_last_capture_modal
                && let Some(ref exam) = snap.current_exam
            {
                accent_bar_card(ui, tokens, tokens.accent_primary, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        status_badge(
                            ui,
                            &format!("{} {}", exam.questions.len(), tr(lang, "câu", "questions")),
                            tokens.accent_primary,
                        );
                        ui.strong(exam.title.as_deref().unwrap_or("Untitled"));
                        if exam.shared_context_text().is_some() {
                            status_badge(
                                ui,
                                tr(lang, "Có bài đọc chung", "Shared passage"),
                                tokens.status_success,
                            );
                        }
                        ui.label(
                            RichText::new(format!(
                                "hash: {}",
                                &exam.payload_hash[..12.min(exam.payload_hash.len())]
                            ))
                            .monospace()
                            .small()
                            .color(tokens.text_disabled),
                        );
                        if ui
                            .add(styled_button(
                                tr(lang, "Mở Câu hỏi →", "Open Questions →"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.current_page = NavPage::Questions;
                        }
                    });
                });
                ui.add_space(SPACE_MD);
            }

            let render_browser_panel = |ui: &mut egui::Ui, local: &mut UiLocalState| {
                card_frame(tokens).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(lang, "Browser Capture Studio", "Browser Capture Studio"))
                                .size(16.0)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (txt, col) = match &snap.capture_state {
                                CaptureState::Listening | CaptureState::PayloadReceived => (
                                    tr(lang, "● Đang lắng nghe", "● Listening"),
                                    tokens.status_success,
                                ),
                                CaptureState::Failed(_) => {
                                    (tr(lang, "● Thất bại", "● Failed"), tokens.status_danger)
                                }
                                CaptureState::DiscoveringBrowser
                                | CaptureState::LaunchingBrowser
                                | CaptureState::WaitingForUser => (
                                    tr(lang, "● Đang kết nối", "● Connecting"),
                                    tokens.accent_primary,
                                ),
                                _ => (tr(lang, "Chờ kết nối", "Inactive"), tokens.text_secondary),
                            };
                            status_badge(ui, txt, col);
                        });
                    });
                    ui.add_space(SPACE_SM);

                    // Detected browser strip
                    raised_card_frame(tokens, tokens.border_subtle)
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            if snap.discovered_browsers.is_empty() {
                                ui.label(
                                    RichText::new(tr(
                                        lang,
                                        "Chưa phát hiện trình duyệt hỗ trợ trên PATH. Chọn đường dẫn file chạy bên dưới hoặc dùng Import JSON.",
                                        "No supported browser found on PATH. Pick an executable below or use Import JSON.",
                                    ))
                                    .color(tokens.status_warning),
                                );
                            } else {
                                for b in &snap.discovered_browsers {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(&b.display_name)
                                                .strong()
                                                .color(tokens.text_primary),
                                        );
                                        status_badge(ui, b.protocol.label(), tokens.accent_primary);
                                        ui.label(
                                            RichText::new(b.executable_path.display().to_string())
                                                .monospace()
                                                .small()
                                                .color(tokens.text_disabled),
                                        );
                                    });
                                }
                            }
                        });

                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(tr(lang, "Trình duyệt ưu tiên", "Preferred browser"))
                            .small()
                            .strong()
                            .color(tokens.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let mut selected_browser = snap.config.capture.browser.clone();
                        let mut changed_pref = false;
                        let mut choices: Vec<&str> = vec![
                            "auto", "firefox", "chrome", "chromium", "edge", "brave", "vivaldi",
                            "opera",
                        ];
                        for b in &snap.discovered_browsers {
                            let key = b.kind.pref_key();
                            if key != "custom" && !choices.contains(&key) {
                                choices.push(key);
                            }
                        }
                        for b in choices {
                            if segmented_tab(ui, tokens, selected_browser == b, b).clicked() {
                                selected_browser = b.to_string();
                                changed_pref = true;
                            }
                        }
                        if changed_pref {
                            let mut cfg = snap.config.clone();
                            cfg.capture.browser = selected_browser;
                            local.settings_draft = None;
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                let _ = c.save_config(cfg).await;
                            });
                        }
                    });

                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut local.custom_browser_input)
                                .hint_text(tr(
                                    lang,
                                    "Đường dẫn tùy chọn (/usr/bin/firefox, /usr/bin/chromium)...",
                                    "Optional executable (/usr/bin/firefox, /usr/bin/chromium)...",
                                ))
                                .desired_width(220.0),
                        );
                        if ui
                            .add(styled_button(
                                tr(lang, "Chọn...", "Browse..."),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new().pick_file()
                        {
                            local.custom_browser_input = path.display().to_string();
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Áp dụng", "Apply"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            let mut cfg = snap.config.clone();
                            let trimmed = local.custom_browser_input.trim().to_string();
                            cfg.capture.custom_browser_path = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            };
                            local.settings_draft = None;
                            let c = ctrl.clone();
                            rt.spawn(async move {
                                let _ = c.save_config(cfg).await;
                                c.refresh_discovered_browsers();
                            });
                            local.push_toast(
                                ToastLevel::Info,
                                tr(
                                    lang,
                                    "Đã cập nhật danh sách trình duyệt.",
                                    "Browser list updated.",
                                ),
                            );
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Quét lại", "Rescan"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            ctrl.refresh_discovered_browsers();
                        }
                    });

                    ui.add_space(SPACE_MD);
                    ui.label(
                        RichText::new(tr(lang, "Tự động hóa", "Automation"))
                            .small()
                            .strong()
                            .color(tokens.text_secondary),
                    );
                    ui.add_space(4.0);

                    let mut auto_listen = snap.config.capture.auto_listen_on_startup;
                    let mut auto_ai = snap.config.capture.auto_analyze_on_capture;
                    let mut auto_jump = snap.config.capture.auto_show_results_on_capture;
                    let mut in_browser_popup = snap.config.capture.browser_popup_enabled;
                    let c1 = toggle_switch(
                        ui,
                        tokens,
                        &mut auto_listen,
                        tr(
                            lang,
                            "Tự lắng nghe khi khởi động Minato IOE",
                            "Auto-listen on startup",
                        ),
                    );
                    let c2 = toggle_switch(
                        ui,
                        tokens,
                        &mut auto_ai,
                        tr(
                            lang,
                            "Tự động giải AI ngay khi bắt được đề",
                            "Auto-analyze when exam is captured",
                        ),
                    );
                    let c3 = toggle_switch(
                        ui,
                        tokens,
                        &mut auto_jump,
                        tr(
                            lang,
                            "Tự chuyển sang Bảng đáp án khi bắt đề",
                            "Auto-switch to Answers on capture",
                        ),
                    );
                    let c4 = toggle_switch(
                        ui,
                        tokens,
                        &mut in_browser_popup,
                        tr(
                            lang,
                            "Hiện popup đáp án nổi trong trình duyệt",
                            "Show floating answer popup in browser",
                        ),
                    );
                    if c1 || c2 || c3 || c4 {
                        let mut cfg = snap.config.clone();
                        cfg.capture.auto_listen_on_startup = auto_listen;
                        cfg.capture.auto_analyze_on_capture = auto_ai;
                        cfg.capture.auto_show_results_on_capture = auto_jump;
                        cfg.capture.browser_popup_enabled = in_browser_popup;
                        local.settings_draft = None;
                        let c = ctrl.clone();
                        rt.spawn(async move {
                            let _ = c.save_config(cfg).await;
                        });
                    }

                    ui.add_space(SPACE_MD);
                    let is_running = snap.active_capture_session_id.is_some();
                    let has_browser = !snap.discovered_browsers.is_empty()
                        || snap
                            .config
                            .capture
                            .custom_browser_path
                            .as_deref()
                            .is_some_and(|s| !s.trim().is_empty());

                    ui.horizontal_wrapped(|ui| {
                        if !is_running {
                            if ui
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
                                    if let Err(e) = c.start_browser_capture().await {
                                        c.push_notification(
                                            genio_domain::NotificationLevel::Error,
                                            "Browser Capture",
                                            &e.details().user_message,
                                            ErrorAction::OpenCapture,
                                        );
                                    }
                                });
                            }
                        } else if ui
                            .add(styled_button(
                                tr(lang, "■ Dừng lắng nghe", "■ Stop Capture"),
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

                        if ui
                            .add_enabled(
                                has_browser,
                                styled_button(
                                    tr(
                                        lang,
                                        "Đăng nhập Google / IOE (1 lần)",
                                        "Sign in Google / IOE (once)",
                                    ),
                                    ButtonVariant::Secondary,
                                    tokens,
                                ),
                            )
                            .on_hover_text(tr(
                                lang,
                                "Tạm dừng lắng nghe và mở trình duyệt profile riêng ở chế độ thường để đăng nhập Google mượt mà, sau đó đóng cửa sổ đó và bấm Bắt đầu lắng nghe.",
                                "Opens the dedicated profile without remote debugging so Google Sign-In works cleanly and stays saved.",
                            ))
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

                        if (snap.current_result.is_some() || !snap.active_jobs.is_empty())
                            && ui
                                .add(styled_button(
                                    tr(lang, "Mở Đáp án →", "Open Answers →"),
                                    ButtonVariant::Ghost,
                                    tokens,
                                ))
                                .clicked()
                        {
                            local.current_page = NavPage::Results;
                        }
                    });

                    ui.add_space(SPACE_MD);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Nhật ký thu thập (đã ẩn bí mật)",
                                "Live Event Feed (redacted)",
                            ))
                            .small()
                            .strong()
                            .color(tokens.text_secondary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(ref diag) = snap.last_capture_diagnostics
                                && ui
                                    .small_button(tr(lang, "Copy chẩn đoán", "Copy diagnostics"))
                                    .clicked()
                            {
                                ui.ctx().copy_text(diag.clone());
                                local.set_toast(
                                    tr(lang, "Đã copy chẩn đoán.", "Copied diagnostics."),
                                    false,
                                );
                            }
                        });
                    });
                    ui.add_space(4.0);

                    raised_card_frame(tokens, tokens.border_subtle)
                        .fill(tokens.bg_canvas)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ScrollArea::vertical()
                                .id_salt("capture_feed_scroll")
                                .max_height(165.0)
                                .show(ui, |ui| {
                                    if snap.capture_feed.is_empty() {
                                        ui.label(
                                            RichText::new(tr(
                                                lang,
                                                "Đang chờ sự kiện thu thập...",
                                                "Waiting for capture events...",
                                            ))
                                            .monospace()
                                            .small()
                                            .color(tokens.text_disabled),
                                        );
                                    } else {
                                        for line in &snap.capture_feed {
                                            let col = if line.contains("Bắt được")
                                                || line.contains("Listening")
                                                || line.contains("Tự động phân tích")
                                            {
                                                tokens.status_success
                                            } else if line.contains("không hợp lệ")
                                                || line.contains("Failed")
                                            {
                                                tokens.status_danger
                                            } else if line.contains("Bỏ qua") {
                                                tokens.text_disabled
                                            } else {
                                                tokens.text_secondary
                                            };
                                            ui.label(RichText::new(line).monospace().small().color(col));
                                        }
                                    }
                                });
                        });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Profile: {}  |  Domains: {}",
                            ctrl.paths.browser_profile_dir.display(),
                            snap.config.capture.allowed_domains.join(", ")
                        ))
                        .size(11.0)
                        .color(tokens.text_disabled),
                    );
                });
            };

            let render_import_panel = |ui: &mut egui::Ui, local: &mut UiLocalState| {
                card_frame(tokens).show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Import JSON (Không cần trình duyệt)",
                            "Offline JSON Import",
                        ))
                        .size(16.0)
                        .strong(),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Kéo-thả file .json vào bất kỳ đâu trong cửa sổ, hoặc dán trực tiếp payload getinfo bên dưới.",
                            "Drag-drop any .json file onto this window, or paste a getinfo payload below.",
                        ))
                        .small()
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(styled_button(
                                tr(lang, "Chọn file JSON...", "Choose JSON..."),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("JSON", &["json", "out", "txt"])
                                .pick_file()
                        {
                            match std::fs::read(&path) {
                                Ok(bytes) => {
                                    let preview = ctrl
                                        .preview_import_json(CaptureSource::JsonImport, &bytes);
                                    local.import_error = preview.error_message.clone();
                                    local.import_preview = Some(preview);
                                }
                                Err(e) => {
                                    local.import_error = Some(format!("Lỗi đọc file: {e}"));
                                }
                            }
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Dán Clipboard", "Paste"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            if let Some(txt) = read_clipboard_text() {
                                local.paste_json_text = txt;
                                local.import_error = None;
                            } else {
                                local.import_error = Some(
                                    tr(
                                        lang,
                                        "Không đọc được văn bản từ Clipboard.",
                                        "Could not read text from clipboard.",
                                    )
                                    .to_string(),
                                );
                            }
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Kiểm tra JSON", "Validate JSON"),
                                ButtonVariant::Primary,
                                tokens,
                            ))
                            .clicked()
                        {
                            let preview = ctrl.preview_import_json(
                                CaptureSource::JsonPaste,
                                local.paste_json_text.as_bytes(),
                            );
                            local.import_error = preview.error_message.clone();
                            local.import_preview = Some(preview);
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Xóa", "Clear"),
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.paste_json_text.clear();
                            local.import_preview = None;
                            local.import_error = None;
                        }
                    });

                    ui.add_space(SPACE_SM);
                    ScrollArea::vertical()
                        .id_salt("paste_json_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut local.paste_json_text)
                                    .hint_text(tr(
                                        lang,
                                        "Dán JSON getinfo vào đây...",
                                        "Paste getinfo JSON here...",
                                    ))
                                    .desired_rows(7)
                                    .desired_width(f32::INFINITY)
                                    .code_editor(),
                            );
                        });

                    if let Some(ref err) = local.import_error {
                        ui.add_space(SPACE_SM);
                        accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
                            ui.label(RichText::new(err).color(tokens.status_danger));
                        });
                    }

                    if let Some(ref preview) = local.import_preview {
                        ui.add_space(SPACE_SM);
                        if let Some(ref report) = preview.report {
                            raised_card_frame(tokens, tokens.status_success.linear_multiply(0.5))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        status_badge(
                                            ui,
                                            &format!(
                                                "{} {}",
                                                report.parsed_count,
                                                tr(lang, "câu hợp lệ", "valid")
                                            ),
                                            tokens.status_success,
                                        );
                                        if report.snapshot.shared_context_text().is_some() {
                                            status_badge(
                                                ui,
                                                tr(lang, "Có bài đọc chung", "Shared passage"),
                                                tokens.accent_primary,
                                            );
                                        }
                                        if !report.snapshot.warnings.is_empty() {
                                            status_badge(
                                                ui,
                                                &format!(
                                                    "{} {}",
                                                    report.snapshot.warnings.len(),
                                                    tr(lang, "cảnh báo", "warnings")
                                                ),
                                                tokens.status_warning,
                                            );
                                        }
                                        if report.redacted_fields_count > 0 {
                                            status_badge(
                                                ui,
                                                &format!(
                                                    "{} {}",
                                                    tr(lang, "Đã ẩn", "Redacted"),
                                                    report.redacted_fields_count
                                                ),
                                                tokens.accent_secondary,
                                            );
                                        }
                                    });
                                    ui.add_space(SPACE_SM);
                                    if ui
                                        .add(styled_button(
                                            tr(
                                                lang,
                                                "Dùng đề này → Xem câu hỏi",
                                                "Use exam → Questions",
                                            ),
                                            ButtonVariant::Primary,
                                            tokens,
                                        ))
                                        .clicked()
                                    {
                                        let c = ctrl.clone();
                                        let rep = report.clone();
                                        rt.spawn(async move {
                                            let _ = c.confirm_import_report(rep).await;
                                        });
                                        local.selected_question_idx = 0;
                                        local.current_page = NavPage::Questions;
                                    }
                                });
                        }
                        ui.add_space(6.0);
                        ui.collapsing(
                            tr(lang, "Xem trước JSON (đã ẩn bí mật)", "Redacted JSON Preview"),
                            |ui| {
                                ScrollArea::vertical()
                                    .id_salt("redacted_preview_scroll")
                                    .max_height(150.0)
                                    .show(ui, |ui| {
                                        ui.monospace(&preview.redacted_json_pretty);
                                    });
                            },
                        );
                    }
                });
            };

            if ui.available_width() < 860.0 {
                render_browser_panel(ui, local);
                ui.add_space(SPACE_MD);
                render_import_panel(ui, local);
            } else {
                ui.columns(2, |cols| {
                    render_browser_panel(&mut cols[0], local);
                    render_import_panel(&mut cols[1], local);
                });
            }
        });
}
