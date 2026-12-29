use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot, runtime_environment_summary};
use genio_domain::{AnalysisMode, Language, ThemeMode};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, card_frame, raised_card_frame, status_badge, styled_button,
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

    ui.label(
        RichText::new(tr(lang, "Cài đặt", "Settings"))
            .size(21.0)
            .strong(),
    );
    ui.add_space(SPACE_SM);

    ui.horizontal_wrapped(|ui| {
        for (tab, label) in [
            (SettingsTab::Appearance, tr(lang, "Giao diện", "Appearance")),
            (
                SettingsTab::Capture,
                tr(lang, "Thu thập & AI", "Capture & AI"),
            ),
            (
                SettingsTab::Performance,
                tr(lang, "Hiệu năng", "Performance"),
            ),
            (
                SettingsTab::Storage,
                tr(lang, "Lưu trữ & Di chuyển", "Storage & Migration"),
            ),
            (SettingsTab::Startup, tr(lang, "Khởi động", "Startup")),
            (SettingsTab::About, tr(lang, "Thông tin", "About")),
        ] {
            ui.selectable_value(&mut local.settings_tab, tab, label);
        }
    });
    ui.add_space(SPACE_SM);

    let mut reset_draft = false;
    let body_h = (ui.available_height() - 80.0).clamp(240.0, 460.0);

    card_frame(tokens).show(ui, |ui| {
        ScrollArea::vertical()
            .id_salt("settings_body_scroll")
            .max_height(body_h)
            .show(ui, |ui| match local.settings_tab {
                SettingsTab::Appearance => {
                    ui.label(
                        RichText::new(tr(lang, "Giao diện & Ngôn ngữ", "Appearance & Language"))
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal(|ui| {
                        ui.label(tr(lang, "Chủ đề:", "Theme:"));
                        for (m, name) in [
                            (ThemeMode::Dark, "Graphite Night (Dark)"),
                            (ThemeMode::Light, "Cloud Paper (Light)"),
                            (ThemeMode::System, "System"),
                        ] {
                            ui.selectable_value(&mut draft.app.theme, m, name);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(tr(lang, "Ngôn ngữ:", "Language:"));
                        ui.selectable_value(&mut draft.app.language, Language::Vi, "Tiếng Việt");
                        ui.selectable_value(&mut draft.app.language, Language::En, "English");
                    });
                    ui.add(
                        egui::Slider::new(&mut draft.app.ui_scale, 0.9..=1.5)
                            .text(tr(lang, "Tỷ lệ giao diện (UI Scale)", "UI Scale")),
                    );
                    ui.checkbox(
                        &mut draft.app.reduce_motion,
                        tr(lang, "Giảm hiệu ứng chuyển động", "Reduce motion"),
                    );
                }
                SettingsTab::Capture => {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Trình duyệt CDP & Mặc định AI",
                            "Browser Capture & AI Defaults",
                        ))
                        .size(15.0)
                        .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(lang, "Trình duyệt:", "Browser:"));
                        for b in [
                            "auto", "firefox", "chrome", "chromium", "edge", "brave", "vivaldi",
                            "opera",
                        ] {
                            if ui.selectable_label(draft.capture.browser == b, b).clicked() {
                                draft.capture.browser = b.to_string();
                            }
                        }
                    });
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
                                    .hint_text("/usr/bin/chromium")
                                    .desired_width(260.0),
                            )
                            .changed()
                        {
                            let trimmed = custom_path.trim().to_string();
                            draft.capture.custom_browser_path =
                                if trimmed.is_empty() { None } else { Some(trimmed) };
                        }
                    });
                    ui.checkbox(
                        &mut draft.capture.auto_close_browser_on_exit,
                        tr(
                            lang,
                            "Đóng trình duyệt do Minato IOE mở khi thoát ứng dụng",
                            "Close Minato IOE-owned browser on app exit",
                        ),
                    );
                    ui.checkbox(
                        &mut draft.capture.auto_listen_on_startup,
                        tr(
                            lang,
                            "Tự mở & lắng nghe Browser khi khởi động",
                            "Auto-open & listen with Browser on startup",
                        ),
                    );
                    ui.checkbox(
                        &mut draft.capture.auto_analyze_on_capture,
                        tr(
                            lang,
                            "Tự động giải AI khi Browser bắt được đề",
                            "Auto-analyze with default AI provider on capture",
                        ),
                    );
                    ui.checkbox(
                        &mut draft.capture.auto_show_results_on_capture,
                        tr(
                            lang,
                            "Tự chuyển sang Bảng đáp án khi bắt được đề",
                            "Auto-switch to Answers when exam is captured",
                        ),
                    );
                    ui.checkbox(
                        &mut draft.capture.browser_popup_enabled,
                        tr(
                            lang,
                            "Hiện popup đáp án gọn trong trình duyệt",
                            "Show floating answer popup inside browser",
                        ),
                    );
                    let mut domains_csv = draft.capture.allowed_domains.join(", ");
                    ui.horizontal(|ui| {
                        ui.label(tr(lang, "Tên miền cho phép:", "Allowed capture domains:"));
                        if ui
                            .add(egui::TextEdit::singleline(&mut domains_csv).desired_width(300.0))
                            .changed()
                        {
                            draft.capture.allowed_domains = domains_csv
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    });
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
                            ui.selectable_value(&mut draft.analysis.default_mode, m, lbl);
                        }
                    });
                    ui.checkbox(
                        &mut draft.analysis.repair_malformed_output,
                        tr(
                            lang,
                            "Thử gọi sửa JSON 1 lần khi AI trả về sai định dạng",
                            "Attempt 1 repair call on malformed AI JSON",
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
                        .size(15.0)
                        .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.checkbox(
                        &mut draft.app.low_resource_mode,
                        tr(
                            lang,
                            "Chế độ tiết kiệm tài nguyên (tắt hiệu ứng, giới hạn 1 job song song, phân trang gọn)",
                            "Low Resource Mode (disable motion, limit concurrency to 1, smaller pages & log view)",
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
                    ui.separator();
                    ui.label(RichText::new(tr(lang, "Thông báo", "Notifications")).strong());
                    ui.checkbox(
                        &mut draft.notifications.on_completion,
                        tr(lang, "Thông báo khi hoàn tất", "Notify on completion"),
                    );
                    ui.checkbox(
                        &mut draft.notifications.on_needs_review,
                        tr(lang, "Thông báo khi cần kiểm tra lại", "Notify on needs review"),
                    );
                    ui.checkbox(
                        &mut draft.notifications.on_failure,
                        tr(lang, "Thông báo khi có lỗi", "Notify on failure"),
                    );
                }
                SettingsTab::Storage => {
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Lưu trữ & Di chuyển cấu hình (Windows → Linux)",
                            "Storage & Portable Config Migration (Windows -> Linux)",
                        ))
                        .size(15.0)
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
                    ui.checkbox(
                        &mut draft.storage.raw_payload_retention,
                        tr(
                            lang,
                            "Giữ raw payload debug (mặc định TẮT)",
                            "Raw payload debug retention (default OFF)",
                        ),
                    );

                    ui.separator();
                    ui.label(
                        RichText::new(tr(
                            lang,
                            "Xuất / Nhập cấu hình di động (không bao gồm API key)",
                            "Portable Config Export / Import (secrets stripped)",
                        ))
                        .strong(),
                    );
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
                        raised_card_frame(tokens, tokens.accent_primary).show(ui, |ui| {
                            ui.label(RichText::new(&prev.summary).color(tokens.text_primary));
                            ui.add_space(4.0);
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

                    ui.separator();
                    ui.label(RichText::new(tr(lang, "Vùng nguy hiểm", "Danger Zone")).strong());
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
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Xác nhận xóa toàn bộ lịch sử, config và secret trong Keyring?",
                                "Confirm deleting all history, config, and stored secrets?",
                            ))
                            .color(tokens.status_danger),
                        );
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
                    }
                }
                SettingsTab::Startup => {
                    ui.label(
                        RichText::new(tr(lang, "Khởi động hệ thống", "Startup & Autostart"))
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(SPACE_SM);
                    ui.checkbox(
                        &mut draft.app.start_on_login,
                        tr(
                            lang,
                            "Tự khởi động Minato IOE khi đăng nhập (XDG Autostart)",
                            "Launch Minato IOE automatically on login (XDG Autostart)",
                        ),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Autostart entry: {}",
                            ctrl.paths.autostart_file.display()
                        ))
                        .small()
                        .color(tokens.text_secondary),
                    );
                }
                SettingsTab::About => {
                    ui.label(
                        RichText::new(format!("Minato IOE v{}", env!("CARGO_PKG_VERSION")))
                            .size(16.0)
                            .strong(),
                    );
                    ui.label(
                        RichText::new(
                            "Native Linux & Windows desktop application (Rust / eframe / egui_glow)",
                        )
                        .color(tokens.text_secondary),
                    );
                    ui.add_space(SPACE_SM);
                    ui.horizontal_wrapped(|ui| {
                        status_badge(ui, &snap.secrets_backend_label, tokens.accent_primary);
                        status_badge(ui, &runtime_environment_summary(), tokens.text_secondary);
                    });
                    ui.add_space(SPACE_MD);
                    ui.label(RichText::new("XDG Paths").strong());
                    ui.monospace(format!("Config:  {}", ctrl.paths.config_file.display()));
                    ui.monospace(format!("Data:    {}", ctrl.paths.data_dir.display()));
                    ui.monospace(format!("Logs:    {}", ctrl.paths.logs_dir.display()));
                    ui.monospace(format!("Cache:   {}", ctrl.paths.cache_dir.display()));
                    ui.monospace(format!(
                        "Profile: {}",
                        ctrl.paths.browser_profile_dir.display()
                    ));
                }
            });

        ui.add_space(SPACE_SM);
        ui.separator();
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
                    tr(lang, "Đã lưu cấu hình.", "Settings saved.").to_string(),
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
                ui.label(RichText::new(st).color(tokens.status_success));
            }
        });
    });

    if !reset_draft {
        local.settings_draft = Some(draft);
    }
}
