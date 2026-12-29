use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, UiStateSnapshot};
use genio_domain::{
    AppLifecycleState, AuthMode, ExportedProviderProfile, HttpMethodKind, ProviderKind,
    ProviderProfile, StreamFormat,
};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::components::{
    ButtonVariant, accent_bar_card, card_frame, page_header, raised_card_frame, status_badge,
    styled_button,
};
use crate::provider_editor::render_provider_editor;
use crate::state::{ToastLevel, UiLocalState, tr};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_providers(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    snap: &UiStateSnapshot,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let lang = snap.config.app.language;

    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            page_header(
                ui,
                tokens,
                "AI Providers",
                tr(
                    lang,
                    "Quản lý kết nối Gemini, OpenAI-Compatible hoặc Custom REST — khóa API luôn lưu trong OS Keyring.",
                    "Manage Gemini, OpenAI-Compatible, or Custom REST profiles — API keys stay in OS Keyring.",
                ),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(styled_button(
                    tr(lang, "Nhập JSON", "Import JSON"),
                    ButtonVariant::Ghost,
                    tokens,
                ))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                && let Ok(txt) = std::fs::read_to_string(path)
                && let Ok(exp) = serde_json::from_str::<ExportedProviderProfile>(&txt)
            {
                let mut p = exp.profile;
                p.id = format!("imp-{}", &Uuid::new_v4().to_string()[..6]);
                p.secret_ref = None;
                local.editing_profile = Some(p);
                local.editor_api_key.clear();
                local.editor_error = Some(
                    tr(
                        lang,
                        "Profile đã import chưa có API key — vui lòng nhập key mới.",
                        "Imported profile has no API key — please enter a key before saving.",
                    )
                    .to_string(),
                );
            }
            if ui
                .add(styled_button(
                    "+ Custom REST",
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                local.editing_profile = Some(ProviderProfile {
                    id: format!("custom-{}", &Uuid::new_v4().to_string()[..6]),
                    name: "Custom REST".into(),
                    kind: ProviderKind::CustomRest,
                    base_url: "https://example.invalid".into(),
                    path: "/v1/generate".into(),
                    model: "custom-model".into(),
                    auth_mode: AuthMode::Bearer,
                    method: HttpMethodKind::Post,
                    body_template: Some(
                        r#"{"model":"{{model}}","messages":"{{messages_json}}"}"#.into(),
                    ),
                    response_extractor_path: Some("data.result.text".into()),
                    is_default: snap.config.providers.is_empty(),
                    ..Default::default()
                });
                local.editor_api_key.clear();
                local.editor_delete_key = false;
                local.editor_error = None;
            }
            if ui
                .add(styled_button(
                    "+ OpenAI",
                    ButtonVariant::Secondary,
                    tokens,
                ))
                .clicked()
            {
                local.editing_profile = Some(ProviderProfile {
                    id: format!("openai-{}", &Uuid::new_v4().to_string()[..6]),
                    name: "OpenAI Compatible".into(),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: "https://api.openai.com/v1".into(),
                    path: "/chat/completions".into(),
                    model: "gpt-4o-mini".into(),
                    auth_mode: AuthMode::Bearer,
                    stream_format: StreamFormat::Sse,
                    is_default: snap.config.providers.is_empty(),
                    ..Default::default()
                });
                local.editor_api_key.clear();
                local.editor_delete_key = false;
                local.editor_error = None;
            }
            if ui
                .add(styled_button("+ Gemini", ButtonVariant::Primary, tokens))
                .clicked()
            {
                local.editing_profile = Some(ProviderProfile {
                    id: format!("gemini-{}", &Uuid::new_v4().to_string()[..6]),
                    name: "Gemini Native".into(),
                    kind: ProviderKind::GeminiNative,
                    stream_format: StreamFormat::Sse,
                    is_default: snap.config.providers.is_empty(),
                    ..Default::default()
                });
                local.editor_api_key.clear();
                local.editor_delete_key = false;
                local.editor_error = None;
            }
        });
    });

    if snap.lifecycle == AppLifecycleState::SecretsUnavailable {
        ui.add_space(SPACE_SM);
        accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
            ui.horizontal_wrapped(|ui| {
                status_badge(
                    ui,
                    tr(lang, "Keyring không khả dụng", "Keyring Unavailable"),
                    tokens.status_danger,
                );
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Không thể đọc/ghi API key vì Secret Service bị khóa hoặc chưa chạy. Minato IOE không lưu API key ra file thường.",
                        "Cannot read or store API keys while Secret Service is locked/unavailable.",
                    ))
                    .color(tokens.text_primary),
                );
                if ui
                    .add(styled_button(
                        tr(lang, "Thử lại", "Retry"),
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
                        tr(lang, "Đang kiểm tra lại Keyring...", "Retrying Secret Service..."),
                    );
                }
            });
        });
    }

    if let Some(ref dup_id) = local.duplicate_prompt_id.clone() {
        ui.add_space(SPACE_SM);
        accent_bar_card(ui, tokens, tokens.accent_primary, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(
                    lang,
                    "Nhân bản profile: dùng lại API key cũ hay nhập key mới?",
                    "Duplicate profile: reuse existing API key or require a new key?",
                ));
                if ui
                    .add(styled_button(
                        tr(lang, "Nhập key mới", "New key"),
                        ButtonVariant::Primary,
                        tokens,
                    ))
                    .clicked()
                {
                    let c = ctrl.clone();
                    let pid = dup_id.clone();
                    rt.spawn(async move {
                        let _ = c.duplicate_provider_profile(&pid, false).await;
                    });
                    local.duplicate_prompt_id = None;
                }
                if ui
                    .add(styled_button(
                        tr(lang, "Dùng lại key", "Reuse key"),
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
                {
                    let c = ctrl.clone();
                    let pid = dup_id.clone();
                    rt.spawn(async move {
                        let _ = c.duplicate_provider_profile(&pid, true).await;
                    });
                    local.duplicate_prompt_id = None;
                }
                if ui
                    .add(styled_button(
                        tr(lang, "Hủy", "Cancel"),
                        ButtonVariant::Ghost,
                        tokens,
                    ))
                    .clicked()
                {
                    local.duplicate_prompt_id = None;
                }
            });
        });
    }

    ui.add_space(SPACE_MD);

    let panel_height = (ui.available_height() - 22.0).clamp(280.0, 580.0);

    ui.columns(2, |cols| {
        card_frame(tokens).show(&mut cols[0], |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr(lang, "Danh sách Profiles", "Configured Profiles"))
                        .size(15.5)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    status_badge(ui, &snap.secrets_backend_label, tokens.accent_secondary);
                });
            });
            ui.add_space(SPACE_SM);

            ScrollArea::vertical()
                .id_salt("providers_list_scroll")
                .max_height(panel_height)
                .show(ui, |ui| {
                    if snap.config.providers.is_empty() {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Chưa có profile nào. Nhấn + Gemini ở góc trên phải để thiết lập trong 10 giây.",
                                "No profiles yet. Click + Gemini in the top-right corner to get started.",
                            ))
                            .color(tokens.text_secondary),
                        );
                    }
                    let editing_id = local.editing_profile.as_ref().map(|p| p.id.clone());
                    for p in &snap.config.providers {
                        let is_selected = editing_id.as_deref() == Some(p.id.as_str());
                        let border = if is_selected {
                            tokens.accent_primary
                        } else {
                            tokens.border_subtle
                        };
                        raised_card_frame(tokens, border)
                            .fill(if is_selected {
                                tokens.accent_primary.linear_multiply(0.08)
                            } else {
                                tokens.surface_2
                            })
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(&p.name).size(14.5).strong());
                                    status_badge(ui, p.kind.display_name(), tokens.accent_primary);
                                    if p.is_default {
                                        status_badge(ui, "Default", tokens.status_success);
                                    }
                                    let has_key = p.auth_mode == AuthMode::None
                                        || snap.secret_present.contains(&p.id);
                                    status_badge(
                                        ui,
                                        if has_key {
                                            tr(lang, "Key: Đã lưu", "Key: Ready")
                                        } else {
                                            tr(lang, "Thiếu key", "Missing key")
                                        },
                                        if has_key {
                                            tokens.status_success
                                        } else {
                                            tokens.status_warning
                                        },
                                    );
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(format!("{} · {}", p.model, p.preview_final_url()))
                                        .small()
                                        .color(tokens.text_secondary),
                                );
                                if let Some(ref msg) = p.last_test_message {
                                    let col = if p.last_test_ok == Some(true) {
                                        tokens.status_success
                                    } else {
                                        tokens.status_danger
                                    };
                                    ui.label(RichText::new(msg).small().color(col));
                                }
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(styled_button(
                                            tr(lang, "Sửa", "Edit"),
                                            ButtonVariant::Secondary,
                                            tokens,
                                        ))
                                        .clicked()
                                    {
                                        local.editing_profile = Some(p.clone());
                                        local.editor_api_key.clear();
                                        local.editor_delete_key = false;
                                        local.editor_error = None;
                                    }
                                    if ui
                                        .add(styled_button(
                                            "Test",
                                            ButtonVariant::Secondary,
                                            tokens,
                                        ))
                                        .clicked()
                                    {
                                        let c = ctrl.clone();
                                        let pid = p.id.clone();
                                        rt.spawn(async move {
                                            c.test_provider_connection(&pid).await;
                                        });
                                    }
                                    if !p.is_default
                                        && ui
                                            .small_button(tr(lang, "Đặt mặc định", "Set default"))
                                            .clicked()
                                    {
                                        let c = ctrl.clone();
                                        let pid = p.id.clone();
                                        rt.spawn(async move {
                                            let _ = c.set_default_provider(&pid).await;
                                        });
                                    }
                                    if ui.small_button(tr(lang, "Nhân bản", "Duplicate")).clicked()
                                    {
                                        local.duplicate_prompt_id = Some(p.id.clone());
                                    }
                                    if ui.small_button("Export").clicked()
                                        && let Some(path) = rfd::FileDialog::new()
                                            .set_file_name(format!("{}.profile.json", p.id))
                                            .save_file()
                                        && let Ok(j) = serde_json::to_string_pretty(&p.to_export())
                                    {
                                        let _ = std::fs::write(path, j);
                                    }
                                    if ui.small_button(tr(lang, "Xóa", "Delete")).clicked() {
                                        let c = ctrl.clone();
                                        let pid = p.id.clone();
                                        rt.spawn(async move {
                                            let _ = c.delete_provider_profile(&pid).await;
                                        });
                                    }
                                });
                            });
                        ui.add_space(7.0);
                    }

                    if let Some((ref pid, ref tres)) = snap.last_test_result {
                        ui.add_space(4.0);
                        let col = if tres.ok {
                            tokens.status_success
                        } else {
                            tokens.status_danger
                        };
                        accent_bar_card(ui, tokens, col, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Test [{pid}]: {} ({} ms)",
                                    tres.safe_message, tres.duration_ms
                                ))
                                .strong()
                                .color(col),
                            );
                            if let Some(ref prev) = tres.redacted_preview {
                                ui.monospace(prev);
                            }
                        });
                    }
                });
        });

        card_frame(tokens).show(&mut cols[1], |ui| {
            render_provider_editor(ui, tokens, local, ctrl, rt);
        });
    });
}
