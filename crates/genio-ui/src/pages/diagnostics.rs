use std::sync::Arc;

use chrono::Local;
use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot, runtime_environment_summary};
use genio_domain::AppLifecycleState;
use genio_telemetry::LogLevel;
use tokio::runtime::Handle;

use crate::components::{ButtonVariant, card_frame, status_badge, styled_button};
use crate::state::{ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_SM, ThemeTokens};

fn build_diagnostics_header(ctrl: &AppController, snap: &UiStateSnapshot) -> String {
    format!(
        "Minato IOE version: {}\nEnvironment: {}\nLifecycle: {:?}\nSecret backend: {}\nConfig dir: {}\nData dir: {}\nState/Logs dir: {}\nCache dir: {}\nDetected browsers: {}",
        env!("CARGO_PKG_VERSION"),
        runtime_environment_summary(),
        snap.lifecycle,
        snap.secrets_backend_label,
        ctrl.paths.config_dir.display(),
        ctrl.paths.data_dir.display(),
        ctrl.paths.logs_dir.display(),
        ctrl.paths.cache_dir.display(),
        snap.discovered_browsers.len(),
    )
}

pub fn render_diagnostics(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tr(
                lang,
                "Chẩn đoán & Nhật ký (Đã ẩn bí mật)",
                "Diagnostics & Logs (Redacted)",
            ))
            .size(21.0)
            .strong(),
        );
    });
    ui.add_space(SPACE_SM);

    // Health & XDG paths summary
    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let (sec_label, sec_col) = if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
                (
                    tr(lang, "Keyring: Không khả dụng", "Keyring: Unavailable"),
                    tokens.status_danger,
                )
            } else {
                (
                    tr(lang, "Keyring: Kết nối tốt", "Keyring: Connected"),
                    tokens.status_success,
                )
            };
            status_badge(ui, sec_label, sec_col);
            status_badge(
                ui,
                &format!("Browsers: {}", snap.discovered_browsers.len()),
                if snap.discovered_browsers.is_empty() {
                    tokens.status_warning
                } else {
                    tokens.status_success
                },
            );
            if let Some(ref db_res) = snap.db_integrity_status {
                status_badge(ui, &format!("SQLite: {db_res}"), tokens.status_success);
            }
        });
        ui.add_space(4.0);
        ui.monospace(runtime_environment_summary());
        ui.monospace(format!(
            "config: {}  |  data: {}  |  logs: {}",
            ctrl.paths.config_dir.display(),
            ctrl.paths.data_dir.display(),
            ctrl.paths.logs_dir.display()
        ));
        ui.add_space(SPACE_SM);

        ui.horizontal_wrapped(|ui| {
            if ui
                .add(styled_button(
                    tr(lang, "Xem trước & Xuất báo cáo", "Preview & Export"),
                    ButtonVariant::Primary,
                    tokens,
                ))
                .clicked()
            {
                let bundle = ctrl
                    .logs
                    .export_redacted_bundle(&build_diagnostics_header(ctrl, snap));
                local.log_bundle_preview = Some(bundle);
            }
            if ui
                .add(styled_button(
                    tr(lang, "Copy Diagnostics", "Copy Diagnostics"),
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                let bundle = ctrl
                    .logs
                    .export_redacted_bundle(&build_diagnostics_header(ctrl, snap));
                ui.ctx().copy_text(bundle);
                local.push_toast(
                    ToastLevel::Success,
                    tr(
                        lang,
                        "Đã copy gói chẩn đoán (đã redact).",
                        "Copied redacted diagnostics.",
                    ),
                );
            }
            if ui
                .add(styled_button(
                    tr(lang, "Kiểm tra SQLite", "Check DB Integrity"),
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                let c = ctrl.clone();
                rt.spawn(async move {
                    let _ = c.check_db_integrity().await;
                });
            }
            if ui
                .add(styled_button(
                    tr(lang, "Sao lưu SQLite", "Backup Database"),
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                let c = ctrl.clone();
                rt.spawn(async move {
                    match c.backup_database_now().await {
                        Ok(dest) => {
                            c.push_notification(
                                genio_domain::NotificationLevel::Success,
                                "SQLite Backup",
                                &format!("Saved backup to {}", dest.display()),
                                genio_domain::ErrorAction::None,
                            );
                        }
                        Err(e) => {
                            c.push_notification(
                                genio_domain::NotificationLevel::Error,
                                "SQLite Backup",
                                &e.details().user_message,
                                genio_domain::ErrorAction::OpenDiagnostics,
                            );
                        }
                    }
                });
            }
            if ui
                .add(styled_button(
                    tr(lang, "Thử lại Keyring", "Retry Keyring"),
                    ButtonVariant::Ghost,
                    tokens,
                ))
                .clicked()
            {
                let c = ctrl.clone();
                rt.spawn(async move {
                    let _ = c.retry_secret_store().await;
                });
            }
        });
    });

    if let Some(ref preview_bundle) = local.log_bundle_preview.clone() {
        ui.add_space(SPACE_SM);
        card_frame(tokens).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(tr(
                    lang,
                    "Xem trước gói chẩn đoán (không chứa API key hay cookie)",
                    "Redacted Diagnostics Preview (no API keys or cookies)",
                ));
                if ui
                    .small_button(tr(lang, "Lưu ra file...", "Save to file..."))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_file_name("minato-ioe-diagnostics-redacted.txt")
                        .save_file()
                {
                    let _ = std::fs::write(path, preview_bundle);
                    local.push_toast(
                        ToastLevel::Success,
                        tr(lang, "Đã xuất file chẩn đoán.", "Diagnostics file saved."),
                    );
                }
                if ui.small_button(tr(lang, "Đóng", "Close")).clicked() {
                    local.log_bundle_preview = None;
                }
            });
            ScrollArea::vertical()
                .id_salt("diag_bundle_preview")
                .max_height(150.0)
                .show(ui, |ui| {
                    ui.monospace(preview_bundle);
                });
        });
    }

    ui.add_space(SPACE_SM);
    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("log_level_cb")
                .selected_text(match local.log_level_filter {
                    None => "All levels".to_string(),
                    Some(l) => format!("{l:?}"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut local.log_level_filter, None, "All levels");
                    for lvl in [
                        LogLevel::Error,
                        LogLevel::Warn,
                        LogLevel::Info,
                        LogLevel::Debug,
                    ] {
                        ui.selectable_value(
                            &mut local.log_level_filter,
                            Some(lvl),
                            format!("{lvl:?}"),
                        );
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut local.log_module_filter)
                    .hint_text("Module...")
                    .desired_width(100.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut local.log_job_filter)
                    .hint_text("Job ID...")
                    .desired_width(100.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut local.log_search)
                    .hint_text("Search...")
                    .desired_width(140.0),
            );
        });
        ui.separator();

        let entries = ctrl.logs.snapshot();
        let max_rows = if snap.config.app.low_resource_mode {
            150
        } else {
            400
        };
        let needle = local.log_search.trim().to_ascii_lowercase();
        let mod_filter = local.log_module_filter.trim().to_ascii_lowercase();
        let job_filter = local.log_job_filter.trim().to_ascii_lowercase();
        let scroll_h = (ui.available_height() - 20.0).clamp(180.0, 420.0);

        ScrollArea::vertical()
            .id_salt("diag_logs_scroll")
            .max_height(scroll_h)
            .show(ui, |ui| {
                let mut shown = 0usize;
                for e in entries.iter().rev() {
                    if shown >= max_rows {
                        break;
                    }
                    if let Some(lvl) = local.log_level_filter
                        && e.level != lvl
                    {
                        continue;
                    }
                    if !mod_filter.is_empty()
                        && !e.module.to_ascii_lowercase().contains(&mod_filter)
                    {
                        continue;
                    }
                    if !job_filter.is_empty()
                        && !e
                            .job_id
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&job_filter)
                    {
                        continue;
                    }
                    if !needle.is_empty()
                        && !e.message.to_ascii_lowercase().contains(&needle)
                        && !e.module.to_ascii_lowercase().contains(&needle)
                    {
                        continue;
                    }
                    let color = match e.level {
                        LogLevel::Error => tokens.status_danger,
                        LogLevel::Warn => tokens.status_warning,
                        LogLevel::Info => tokens.text_primary,
                        LogLevel::Debug => tokens.text_disabled,
                    };
                    ui.monospace(
                        RichText::new(format!(
                            "{} [{:?}] [{}] [job={}] {}",
                            e.timestamp.with_timezone(&Local).format("%H:%M:%S"),
                            e.level,
                            e.module,
                            e.job_id.as_deref().unwrap_or("-"),
                            e.message
                        ))
                        .color(color),
                    );
                    shown += 1;
                }
            });
    });
}
