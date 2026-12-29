use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot, runtime_environment_summary};
use genio_domain::{AnalysisMode, Language, ThemeMode};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, page_header, raised_card_frame, segmented_tab,
    status_badge, styled_button, toggle_switch,
};
use crate::state::{SettingsTab, ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_settings(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;
    let mut draft = local
        .settings_draft
        .take()
        .unwrap_or_else(|| snap.config.clone());

    page_header(
        ui,
        tokens,
        tr(lang, "Cài đặt", "Settings"),
        tr(
            lang,
            "Tùy chỉnh giao diện, trình duyệt, chế độ giải AI, hiệu năng và sao lưu di động.",
            "Customize appearance, browser capture, AI defaults, performance, and portable migration.",
        ),
    );
    ui.add_space(SPACE_MD);

    // Segmented Category Bar
    raised_card_frame(tokens, tokens.border_subtle)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (
                        SettingsTab::Appearance,
                        tr(lang, "◈ Giao diện", "◈ Appearance"),
                    ),
                    (
                        SettingsTab::Capture,
                        tr(lang, "◎ Thu thập & AI", "◎ Capture & AI"),
                    ),
                    (
                        SettingsTab::Performance,
                        tr(lang, "◆ Hiệu năng", "◆ Performance"),
                    ),
                    (
                        SettingsTab::Storage,
                        tr(lang, "▤ Lưu trữ & Di chuyển", "▤ Storage & Migration"),
                    ),
                    (SettingsTab::Startup, tr(lang, "◷ Khởi động", "◷ Startup")),
                    (SettingsTab::About, tr(lang, "◉ Thông tin", "◉ About")),
                ] {
                    if segmented_tab(ui, tokens, local.settings_tab == tab, label).clicked() {
                        local.settings_tab = tab;
                    }
                }
            });
        });
    ui.add_space(SPACE_SM);

    let mut reset_draft = false;
    let body_h = (ui.available_height() - 86.0).clamp(240.0, 480.0);

    card_frame(tokens).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt("settings_body_scroll")
            .max_height(body_h)
            .show(ui, |ui| match local.settings_tab {
                SettingsTab::Appearance => {
                    ui.label(
                        RichText::new(tr(lang, "Chủ đề & Ngôn ngữ", "Theme & Language"))
                            .size(16.0)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);

                    ui.horizontal_wrapped(|ui| {
                        for (m, name) in [
                            (ThemeMode::Dark, "☾ Obsidian Mint (Dark)"),
                            (ThemeMode::Light, "☀ Porcelain Mint (Light)"),
                            (ThemeMode::System, "▣ Theo hệ thống (System)"),
                        ] {
                            if segmented_tab(ui, tokens, draft.app.theme == m, name).clicked() {
                                draft.app.theme = m;
                            }
                        }
                    });
                    ui.add_space(SPACE_SM);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Ngôn ngữ:", "Language:"));
                        if segmented_tab(ui, tokens, draft.app.language == Language::Vi, "Tiếng Việt")
                            .clicked()
                        {
                            draft.app.language = Language::Vi;
                        }
                        if segmented_tab(ui, tokens, draft.app.language == Language::En, "English")
                            .clicked()
                        {
                            draft.app.language = Language::En;
                        }
                    });
                    ui.add_space(SPACE_SM);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Tỷ lệ giao diện:", "UI Scale:"));
                        for (val, lbl) in [
                            (0.95_f32, "95%"),
                            (1.0_f32, "100%"),
                            (1.1_f32, "110%"),
                            (1.25_f32, "125%"),
                        ] {
                            if segmented_tab(
                                ui,
                                tokens,
                                (draft.app.ui_scale - val).abs() < 0.02,
                                lbl,
                            )
                            .clicked()
                            {
                                draft.app.ui_scale = val;
                            }
                        }
                    });
                    ui.add(
                        egui::Slider::new(&mut draft.app.ui_scale, 0.9..=1.5)
                            .text(tr(lang, "Tinh chỉnh tỷ lệ", "Fine-tune scale")),
                    );
                    ui.add_space(SPACE_SM);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.app.reduce_motion,
                        tr(lang, "Giảm hiệu ứng chuyển động", "Reduce motion"),
                    );
                }
                SettingsTab::Capture => {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Trình duyệt & Mặc định giải AI",
                            "Browser Capture & AI Defaults",
                        ))
                        .size(16.0)
                        .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Trình duyệt ưu tiên:", "Preferred browser:"));
                        for b in [
                            "auto", "firefox", "chrome", "chromium", "edge", "brave", "vivaldi",
                            "opera",
                        ] {
                            if segmented_tab(ui, tokens, draft.capture.browser == b, b).clicked() {
                                draft.capture.browser = b.to_string();
                            }
                        }
                    });
                    ui.add_space(SPACE_SM);

                    let mut custom_path = draft
                        .capture
                        .custom_browser_path
                        .clone()
                        .unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label(tr(lang, "Đường dẫn tùy chọn:", "Custom executable:"));
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut custom_path)
                                    .hint_text("/usr/bin/firefox hoặc /usr/bin/chromium")
                                    .desired_width(280.0),
                            )
                            .changed()
                        {
                            let trimmed = custom_path.trim().to_string();
                            draft.capture.custom_browser_path =
                                if trimmed.is_empty() { None } else { Some(trimmed) };
                        }
                    });
                    ui.add_space(SPACE_SM);

                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.capture.auto_close_browser_on_exit,
                        tr(
                            lang,
                            "Đóng trình duyệt do Minato IOE mở khi thoát ứng dụng",
                            "Close Minato IOE-owned browser on app exit",
                        ),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.capture.auto_listen_on_startup,
                        tr(
                            lang,
                            "Tự mở & lắng nghe Browser khi khởi động",
                            "Auto-open & listen with Browser on startup",
                        ),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.capture.auto_analyze_on_capture,
                        tr(
                            lang,
                            "Tự động giải AI khi Browser bắt được đề",
                            "Auto-analyze with default AI provider on capture",
                        ),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.capture.auto_show_results_on_capture,
                        tr(
                            lang,
                            "Tự chuyển sang Bảng đáp án khi bắt được đề",
                            "Auto-switch to Answers when exam is captured",
                        ),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.capture.browser_popup_enabled,
                        tr(
                            lang,
                            "Hiện popup đáp án nổi trong trình duyệt",
                            "Show floating answer popup inside browser",
                        ),
                    );
                    ui.add_space(SPACE_SM);

                    let mut domains_csv = draft.capture.allowed_domains.join(", ");
                    ui.horizontal(|ui| {
                        ui.label(tr(lang, "Tên miền cho phép:", "Allowed capture domains:"));
                        if ui
                            .add(egui::TextEdit::singleline(&mut domains_csv).desired_width(320.0))
                            .changed()
                        {
                            draft.capture.allowed_domains = domains_csv
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    });
                    ui.add_space(SPACE_SM);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Chế độ giải mặc định:", "Default Analysis Mode:"));
                        for m in [
                            AnalysisMode::QuickAnswer,
                            AnalysisMode::Explain,
                            AnalysisMode::DeepReview,
                        ] {
                            let lbl = match lang {
                                Language::Vi => m.label_vi(),
                                Language::En => m.label_en(),
                            };
                            if segmented_tab(ui, tokens, draft.analysis.default_mode == m, lbl)
                                .clicked()
                            {
                                draft.analysis.default_mode = m;
                            }
                        }
                    });
                    ui.add_space(SPACE_SM);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.analysis.repair_malformed_output,
                        tr(
                            lang,
                            "Tự động gọi sửa JSON 1 lần khi AI trả về sai định dạng",
                            "Attempt 1 automatic repair call on malformed AI JSON",
                        ),
                    );
                }
                SettingsTab::Performance => {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Hiệu năng & Chế độ tiết kiệm tài nguyên",
                            "Performance & Low Resource Mode",
                        ))
                        .size(16.0)
                        .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.app.low_resource_mode,
                        tr(
                            lang,
                            "Chế độ tiết kiệm tài nguyên (tắt hiệu ứng, giới hạn 1 job song song)",
                            "Low Resource Mode (disable motion, limit concurrency to 1)",
                        ),
                    );
                    if draft.app.low_resource_mode {
                        draft.app.reduce_motion = true;
                        draft.queue.active_jobs = 1;
                    }
                    ui.add_space(SPACE_SM);
                    ui.add_enabled(
                        !draft.app.low_resource_mode,
                        egui::Slider::new(&mut draft.queue.active_jobs, 1..=3)
                            .text(tr(lang, "Số job tối đa song song", "Max concurrent jobs")),
                    );
                    ui.add_enabled(
                        !draft.app.low_resource_mode,
                        egui::Slider::new(&mut draft.queue.max_parallel_batches, 1..=4).text(tr(
                            lang,
                            "Batch AI song song",
                            "Parallel AI batches",
                        )),
                    );
                    ui.add_space(SPACE_SM);
                    ui.separator();
                    ui.add_space(SPACE_SM);
                    ui.label(RichText::new(tr(lang, "Thông báo", "Notifications")).strong());
                    ui.add_space(4.0);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.notifications.on_completion,
                        tr(lang, "Thông báo khi hoàn tất", "Notify on completion"),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.notifications.on_needs_review,
                        tr(lang, "Thông báo khi cần kiểm tra lại", "Notify on needs review"),
                    );
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.notifications.on_failure,
                        tr(lang, "Thông báo khi có lỗi", "Notify on failure"),
                    );
                }
                SettingsTab::Storage => {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Lưu trữ & Di chuyển cấu hình (Windows → Linux)",
                            "Storage & Portable Migration",
                        ))
                        .size(16.0)
                        .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.add(
                        egui::Slider::new(&mut draft.storage.history_limit, 50..=2000).text(tr(
                            lang,
                            "Giới hạn số bản ghi lịch sử",
                            "History retention limit",
                        )),
                    );
                    ui.add_space(4.0);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.storage.raw_payload_retention,
                        tr(
                            lang,
                            "Giữ raw payload debug (mặc định TẮT)",
                            "Raw payload debug retention (default OFF)",
                        ),
                    );

                    ui.add_space(SPACE_SM);
                    ui.separator();
                    ui.add_space(SPACE_SM);
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Xuất / Nhập cấu hình di động (đã tách API key)",
                            "Portable Config Export / Import (secrets stripped)",
                        ))
                        .strong(),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(styled_button(
                                tr(lang, "Xuất cấu hình JSON...", "Export Portable Config..."),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                            && let Ok(json_str) = ctrl.export_portable_config_json()
                            && let Some(path) = rfd::FileDialog::new()
                                .set_file_name("minato-ioe-portable-config.json")
                                .save_file()
                            && std::fs::write(path, json_str).is_ok()
                        {
                            local.push_toast(
                                ToastLevel::Success,
                                tr(
                                    lang,
                                    "Đã xuất cấu hình di động (đã tách API key).",
                                    "Exported portable config (secrets stripped).",
                                ),
                            );
                        }
                        if ui
                            .add(styled_button(
                                tr(
                                    lang,
                                    "Nhập cấu hình (Xem trước)...",
                                    "Import Config (Preview)...",
                                ),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Config", &["json", "toml"])
                                .pick_file()
                            && let Ok(raw) = std::fs::read_to_string(path)
                        {
                            match ctrl.preview_portable_config_import(&raw) {
                                Ok(prev) => {
                                    local.portable_import_preview = Some(prev);
                                }
                                Err(e) => {
                                    local.push_toast(ToastLevel::Error, e.details().user_message);
                                }
                            }
                        }
                    });

                    if let Some(ref prev) = local.portable_import_preview.clone() {
                        ui.add_space(SPACE_SM);
                        accent_bar_card(ui, tokens, tokens.accent_primary, |ui| {
                            ui.label(RichText::new(&prev.summary).color(tokens.text_primary));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(styled_button(
                                        tr(lang, "Áp dụng cấu hình này", "Apply Import"),
                                        ButtonVariant::Primary,
                                        tokens,
                                    ))
                                    .clicked()
                                {
                                    let c = ctrl.clone();
                                    let p = prev.clone();
                                    rt.spawn(async move {
                                        let _ = c.apply_portable_config_import(p).await;
                                    });
                                    local.portable_import_preview = None;
                                    reset_draft = true;
                                    local.push_toast(
                                        ToastLevel::Success,
                                        tr(lang, "Đã nhập cấu hình an toàn.", "Config imported."),
                                    );
                                }
                                if ui
                                    .add(styled_button(
                                        tr(lang, "Hủy", "Cancel"),
                                        ButtonVariant::Ghost,
                                        tokens,
                                    ))
                                    .clicked()
                                {
                                    local.portable_import_preview = None;
                                }
                            });
                        });
                    }

                    ui.add_space(SPACE_SM);
                    ui.separator();
                    ui.add_space(SPACE_SM);
                    ui.label(RichText::new(tr(lang, "Vùng nguy hiểm", "Danger Zone")).strong());
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(styled_button(
                                tr(lang, "Dọn cache", "Clear cache"),
                                ButtonVariant::Secondary,
                                tokens,
                            ))
                            .clicked()
                        {
                            let removed = ctrl.clear_cache().unwrap_or(0);
                            local.settings_status = Some(format!("Đã xóa {removed} mục cache."));
                        }
                        if ui
                            .add(styled_button(
                                tr(lang, "Xóa toàn bộ dữ liệu cục bộ", "Delete all local data"),
                                ButtonVariant::Danger,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.confirm_delete_all = true;
                        }
                    });

                    if local.confirm_delete_all {
                        ui.add_space(6.0);
                        accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Xác nhận xóa toàn bộ lịch sử, config và secret trong Keyring?",
                                    "Confirm deleting all history, config, and stored secrets?",
                                ))
                                .color(tokens.status_danger),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(styled_button(
                                        tr(lang, "Hủy", "Cancel"),
                                        ButtonVariant::Secondary,
                                        tokens,
                                    ))
                                    .clicked()
                                {
                                    local.confirm_delete_all = false;
                                }
                                if ui
                                    .add(styled_button(
                                        tr(lang, "Xác nhận xóa tất cả", "Confirm Delete All"),
                                        ButtonVariant::Danger,
                                        tokens,
                                    ))
                                    .clicked()
                                {
                                    let c = ctrl.clone();
                                    rt.spawn(async move {
                                        let _ = c.delete_all_local_data().await;
                                    });
                                    local.confirm_delete_all = false;
                                    reset_draft = true;
                                }
                            });
                        });
                    }
                }
                SettingsTab::Startup => {
                    ui.label(
                        RichText::new(tr(lang, "Khởi động hệ thống", "Startup & Autostart"))
                            .size(16.0)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    toggle_switch(
                        ui,
                        tokens,
                        &mut draft.app.start_on_login,
                        tr(
                            lang,
                            "Tự khởi động Minato IOE khi đăng nhập (XDG Autostart)",
                            "Launch Minato IOE automatically on login (XDG Autostart)",
                        ),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "Autostart entry: {}",
                            ctrl.paths.autostart_file.display()
                        ))
                        .monospace()
                        .small()
                        .color(tokens.text_disabled),
                    );
                }
                SettingsTab::About => {
                    ui.label(
                        RichText::new(format!("Minato IOE v{}", env!("CARGO_PKG_VERSION")))
                            .size(18.0)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(
                            "Native Linux & Windows IOE AI Assistant (Rust / eframe / egui_glow · Obsidian Mint UI)",
                        )
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        status_badge(ui, &snap.secrets_backend_label, tokens.accent_primary);
                        status_badge(ui, &runtime_environment_summary(), tokens.accent_secondary);
                    });
                    ui.add_space(SPACE_MD);
                    raised_card_frame(tokens, tokens.border_subtle).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("XDG Directories").small().strong());
                        ui.add_space(4.0);
                        ui.monospace(format!("Config:  {}", ctrl.paths.config_file.display()));
                        ui.monospace(format!("Data:    {}", ctrl.paths.data_dir.display()));
                        ui.monospace(format!("Logs:    {}", ctrl.paths.logs_dir.display()));
                        ui.monospace(format!("Cache:   {}", ctrl.paths.cache_dir.display()));
                        ui.monospace(format!(
                            "Profile: {}",
                            ctrl.paths.browser_profile_dir.display()
                        ));
                    });
                }
            });

        ui.add_space(SPACE_SM);
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add(styled_button(
                    tr(lang, "Lưu cài đặt", "Save Settings"),
                    ButtonVariant::Primary,
                    tokens,
                ))
                .clicked()
            {
                let c = ctrl.clone();
                let mut cfg = draft.clone();
                cfg.providers = snap.config.providers.clone();
                cfg.default_provider_id = snap.config.default_provider_id.clone();
                rt.spawn(async move {
                    let _ = c.save_config(cfg).await;
                });
                local.settings_status = Some(
                    tr(lang, "✓ Đã lưu cấu hình.", "✓ Settings saved.").to_string(),
                );
            }
            if ui
                .add(styled_button(
                    tr(lang, "Hoàn tác", "Reset draft"),
                    ButtonVariant::Ghost,
                    tokens,
                ))
                .clicked()
            {
                reset_draft = true;
            }
            if let Some(ref st) = local.settings_status {
                ui.label(RichText::new(st).strong().color(tokens.status_success));
            }
        });
    });

    if !reset_draft {
        local.settings_draft = Some(draft);
    }
}
