use std::sync::Arc;

use chrono::Local;
use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot, runtime_environment_summary};
use genio_domain::AppLifecycleState;
use genio_telemetry::LogLevel;
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, card_frame, kpi_tile, page_header, raised_card_frame, segmented_tab,
    styled_button,
};
use crate::state::{ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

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

    page_header(
        ui,
        tokens,
        tr(
            lang,
            "Chẩn đoán & Nhật ký hệ thống",
            "Diagnostics & Redacted Logs",
        ),
        tr(
            lang,
            "Kiểm tra sức khỏe Keyring, SQLite, trình duyệt và theo dõi log vận hành (mọi API key/cookie đã tự ẩn).",
            "Monitor Keyring, SQLite, browser health, and redacted runtime logs.",
        ),
    );
    ui.add_space(SPACE_MD);

    // Health KPI Strip
    let (sec_val, sec_col) = if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
        (tr(lang, "Bị khóa", "Locked"), tokens.status_danger)
    } else {
        (tr(lang, "Sẵn sàng", "Connected"), tokens.status_success)
    };
    let db_val =
        snap.db_integrity_status
            .as_deref()
            .unwrap_or(tr(lang, "Chưa kiểm tra", "Not checked"));
    let db_col = if snap.db_integrity_status.as_deref() == Some("ok") {
        tokens.status_success
    } else {
        tokens.accent_primary
    };
    let b_val = format!("{}", snap.discovered_browsers.len());
    let b_col = if snap.discovered_browsers.is_empty() {
        tokens.status_warning
    } else {
        tokens.status_success
    };

    if ui.available_width() >= 760.0 {
        ui.columns(3, |cols| {
            kpi_tile(
                &mut cols[0],
                tokens,
                "◉",
                "Keyring / Secret Store",
                sec_val,
                &snap.secrets_backend_label,
                sec_col,
            );
            kpi_tile(
                &mut cols[1],
                tokens,
                "◎",
                tr(lang, "Trình duyệt phát hiện", "Detected Browsers"),
                &b_val,
                &runtime_environment_summary(),
                b_col,
            );
            kpi_tile(
                &mut cols[2],
                tokens,
                "▤",
                "SQLite Database",
                db_val,
                &ctrl.paths.data_dir.display().to_string(),
                db_col,
            );
        });
    } else {
        kpi_tile(
            ui,
            tokens,
            "◉",
            "Keyring / SQLite / Browsers",
            sec_val,
            &format!(
                "{} · Browsers: {b_val} · DB: {db_val}",
                snap.secrets_backend_label
            ),
            sec_col,
        );
    }

    ui.add_space(SPACE_SM);

    // Quick Action Toolbar
    card_frame(tokens)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(styled_button(
                        tr(lang, "Xem & Xuất báo cáo", "Preview & Export"),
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
                        tr(lang, "Kiểm tra SQLite", "Check DB"),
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
                        tr(lang, "Sao lưu SQLite", "Backup DB"),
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
                    "Redacted Diagnostics Preview",
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(tr(lang, "Đóng", "Close")).clicked() {
                        local.log_bundle_preview = None;
                    }
                    if ui
                        .small_button(tr(lang, "Lưu ra file...", "Save file..."))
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
                });
            });
            ScrollArea::vertical()
                .id_salt("diag_bundle_preview")
                .max_height(140.0)
                .show(ui, |ui| {
                    ui.monospace(preview_bundle);
                });
        });
    }

    ui.add_space(SPACE_SM);

    // Log Console Card
    card_frame(tokens).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (lvl, lbl) in [
                (None, "ALL"),
                (Some(LogLevel::Error), "ERROR"),
                (Some(LogLevel::Warn), "WARN"),
                (Some(LogLevel::Info), "INFO"),
                (Some(LogLevel::Debug), "DEBUG"),
            ] {
                if segmented_tab(ui, tokens, local.log_level_filter == lvl, lbl).clicked() {
                    local.log_level_filter = lvl;
                }
            }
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
                    .hint_text(tr(lang, "Tìm trong log...", "Search logs..."))
                    .desired_width(150.0),
            );
        });
        ui.add_space(SPACE_SM);

        let entries = ctrl.logs.snapshot();
        let max_rows = if snap.config.app.low_resource_mode {
            150
        } else {
            400
        };
        let needle = local.log_search.trim().to_ascii_lowercase();
        let mod_filter = local.log_module_filter.trim().to_ascii_lowercase();
        let job_filter = local.log_job_filter.trim().to_ascii_lowercase();
        let scroll_h = (ui.available_height() - 18.0).clamp(180.0, 440.0);

        raised_card_frame(tokens, tokens.border_subtle)
            .fill(tokens.bg_canvas)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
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
                            ui.label(
                                RichText::new(format!(
                                    "{} [{:?}] [{}] [job={}] {}",
                                    e.timestamp.with_timezone(&Local).format("%H:%M:%S"),
                                    e.level,
                                    e.module,
                                    e.job_id.as_deref().unwrap_or("-"),
                                    e.message
                                ))
                                .monospace()
                                .small()
                                .color(color),
                            );
                            shown += 1;
                        }
                    });
            });
    });
}
