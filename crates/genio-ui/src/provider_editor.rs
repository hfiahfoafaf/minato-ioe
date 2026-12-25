use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::AppController;
use genio_domain::{
    AuthMode, ErrorAction, HttpMethodKind, NotificationLevel, ProviderKind, StreamFormat,
};
use genio_providers::{
    ALLOWED_PLACEHOLDERS, TemplateContext, extract_json_path, render_safe_json_template,
    validate_header_pair, validate_profile,
};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::components::{ButtonVariant, styled_button};
use crate::state::UiLocalState;
use crate::theme::ThemeTokens;

pub fn render_provider_editor(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let mut close_editor = false;
    let Some(ref mut prof) = local.editing_profile else {
        ui.label(
            RichText::new("Chọn Sửa (Edit) hoặc thêm profile mới ở phía trên để cấu hình.")
                .color(tokens.text_secondary),
        );
        return;
    };

    let editor_h = (ui.available_height() - 16.0).clamp(280.0, 540.0);

    ScrollArea::vertical()
        .id_salt("provider_editor_scroll")
        .max_height(editor_h)
        .show(ui, |ui| {
            ui.label(RichText::new("Provider Editor").size(16.0).strong());
            ui.add_space(6.0);

            egui::CollapsingHeader::new("General")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Profile Name:");
                        ui.text_edit_singleline(&mut prof.name);
                    });
                    ui.label(
                        RichText::new(format!("Type: {}", prof.kind.display_name()))
                            .small()
                            .color(tokens.text_secondary),
                    );
                    ui.checkbox(&mut prof.enabled, "Enabled");
                    ui.checkbox(&mut prof.is_default, "Set as default");
                });

            egui::CollapsingHeader::new("Endpoint")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Base URL:");
                        ui.text_edit_singleline(&mut prof.base_url);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Path:");
                        ui.text_edit_singleline(&mut prof.path);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Model ID:");
                        ui.text_edit_singleline(&mut prof.model);
                    });
                    ui.monospace(format!("Final URL: {}", prof.preview_final_url()));
                    if prof
                        .base_url
                        .trim()
                        .to_ascii_lowercase()
                        .starts_with("http://")
                    {
                        ui.checkbox(
                            &mut prof.allow_insecure_http,
                            RichText::new("Xác nhận dùng HTTP không mã hóa (chỉ dùng nội bộ)")
                                .color(tokens.status_warning),
                        );
                    }
                });

            egui::CollapsingHeader::new("Authentication (Secure Key Storage)")
                .default_open(true)
                .show(ui, |ui| {
                    egui::ComboBox::from_id_salt("auth_mode_cb")
                        .selected_text(format!("{:?}", prof.auth_mode))
                        .show_ui(ui, |ui| {
                            for m in [
                                AuthMode::GoogleApiKey,
                                AuthMode::Bearer,
                                AuthMode::XApiKey,
                                AuthMode::CustomHeader,
                                AuthMode::QueryParam,
                                AuthMode::None,
                            ] {
                                ui.selectable_value(&mut prof.auth_mode, m, format!("{m:?}"));
                            }
                        });

                    if prof.auth_mode == AuthMode::CustomHeader {
                        let mut h = prof.custom_header_name.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label("Custom Header:");
                            ui.text_edit_singleline(&mut h);
                        });
                        prof.custom_header_name = Some(h);
                    } else if prof.auth_mode == AuthMode::QueryParam {
                        ui.label(
                            RichText::new(
                                "Cảnh báo: API key trong query string có thể xuất hiện trong access log proxy.",
                            )
                            .color(tokens.status_warning),
                        );
                        let mut q = prof.query_param_name.clone().unwrap_or_else(|| "key".into());
                        ui.horizontal(|ui| {
                            ui.label("Query param:");
                            ui.text_edit_singleline(&mut q);
                        });
                        prof.query_param_name = Some(q);
                    }

                    if prof.auth_mode != AuthMode::None {
                        ui.horizontal(|ui| {
                            ui.label("API Key:");
                            ui.add(
                                egui::TextEdit::singleline(&mut local.editor_api_key)
                                    .password(!local.editor_show_key)
                                    .hint_text("Để trống nếu giữ key hiện có"),
                            );
                            ui.checkbox(&mut local.editor_show_key, "Show");
                        });
                        ui.checkbox(&mut local.editor_delete_key, "Delete stored key on Save");
                    }
                });

            egui::CollapsingHeader::new("Request & Reliability")
                .default_open(false)
                .show(ui, |ui| {
                    if prof.kind == ProviderKind::CustomRest {
                        ui.horizontal(|ui| {
                            ui.label("HTTP Method:");
                            for m in [
                                HttpMethodKind::Get,
                                HttpMethodKind::Post,
                                HttpMethodKind::Put,
                                HttpMethodKind::Patch,
                            ] {
                                ui.selectable_value(&mut prof.method, m, m.as_str());
                            }
                        });
                    }
                    ui.add(
                        egui::Slider::new(&mut prof.connect_timeout_seconds, 2..=30)
                            .text("Connect timeout (s)"),
                    );
                    ui.add(
                        egui::Slider::new(&mut prof.total_timeout_seconds, 5..=180)
                            .text("Total timeout (s)"),
                    );
                    ui.add(egui::Slider::new(&mut prof.max_retries, 0..=5).text("Max retries"));

                    let mut temp = prof.temperature.unwrap_or(0.2);
                    if ui
                        .add(egui::Slider::new(&mut temp, 0.0..=2.0).text("Temperature"))
                        .changed()
                    {
                        prof.temperature = Some(temp);
                    }

                    ui.separator();
                    ui.label(RichText::new("Extra Headers").strong());
                    let mut remove_key: Option<String> = None;
                    for (k, v) in &prof.extra_headers {
                        ui.horizontal(|ui| {
                            ui.monospace(format!("{k}: {v}"));
                            if ui.small_button("×").clicked() {
                                remove_key = Some(k.clone());
                            }
                        });
                    }
                    if let Some(rk) = remove_key {
                        prof.extra_headers.remove(&rk);
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut local.editor_new_header_k)
                                .hint_text("Header-Name")
                                .desired_width(110.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut local.editor_new_header_v)
                                .hint_text("Value")
                                .desired_width(130.0),
                        );
                        if ui.small_button("+ Add Header").clicked() {
                            match validate_header_pair(
                                &local.editor_new_header_k,
                                &local.editor_new_header_v,
                            ) {
                                Ok(()) => {
                                    prof.extra_headers.insert(
                                        local.editor_new_header_k.trim().to_string(),
                                        local.editor_new_header_v.clone(),
                                    );
                                    local.editor_new_header_k.clear();
                                    local.editor_new_header_v.clear();
                                    local.editor_error = None;
                                }
                                Err(e) => {
                                    local.editor_error = Some(e.details().user_message);
                                }
                            }
                        }
                    });

                    if prof.kind == ProviderKind::CustomRest {
                        ui.separator();
                        ui.label(
                            RichText::new("Custom REST Body Template (Whitelisted AST)").strong(),
                        );
                        ui.label(
                            RichText::new(format!("Allowed: {}", ALLOWED_PLACEHOLDERS.join("  ")))
                                .small()
                                .color(tokens.text_disabled),
                        );
                        let mut tpl = prof.body_template.clone().unwrap_or_default();
                        ui.add(
                            egui::TextEdit::multiline(&mut tpl)
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        );
                        prof.body_template = Some(tpl.clone());

                        if ui.small_button("Test Template Render").clicked() {
                            let ctx = TemplateContext {
                                model: prof.model.clone(),
                                system_prompt: "System sample".into(),
                                user_prompt: "User sample".into(),
                                questions_json: r#"[{"id":"1"}]"#.into(),
                                messages_json: json!([{"role":"user","content":"Hi"}]),
                                max_output_tokens: prof.max_output_tokens.unwrap_or(2048),
                                temperature: prof.temperature.unwrap_or(0.2),
                            };
                            match render_safe_json_template(&tpl, &ctx) {
                                Ok(rendered) => {
                                    local.editor_sample_output = Some(
                                        serde_json::to_string_pretty(&rendered).unwrap_or_default(),
                                    );
                                    local.editor_error = None;
                                }
                                Err(e) => {
                                    local.editor_error = Some(e.details().user_message);
                                }
                            }
                        }
                    }
                });

            egui::CollapsingHeader::new("Response & Mapping Test")
                .default_open(prof.kind == ProviderKind::CustomRest)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Stream format:");
                        for (sf, label) in [
                            (StreamFormat::None, "None"),
                            (StreamFormat::Sse, "SSE"),
                            (StreamFormat::Ndjson, "NDJSON"),
                        ] {
                            ui.selectable_value(&mut prof.stream_format, sf, label);
                        }
                    });

                    let mut ext = prof.response_extractor_path.clone().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label("Extractor path:");
                        ui.add(
                            egui::TextEdit::singleline(&mut ext)
                                .hint_text("e.g. data.result.text or choices.0.message.content"),
                        );
                    });
                    prof.response_extractor_path = if ext.trim().is_empty() {
                        None
                    } else {
                        Some(ext.clone())
                    };

                    ui.label("Sample Response JSON:");
                    ui.add(
                        egui::TextEdit::multiline(&mut local.editor_sample_response_json)
                            .code_editor()
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                    if ui.small_button("Test Response Mapping").clicked() {
                        match serde_json::from_str::<Value>(&local.editor_sample_response_json) {
                            Ok(val) => {
                                if let Some(extracted) = extract_json_path(&val, &ext) {
                                    local.editor_sample_output =
                                        Some(format!("Extracted:\n{extracted}"));
                                } else {
                                    local.editor_sample_output =
                                        Some("Path did not match any field in sample JSON.".into());
                                }
                            }
                            Err(e) => {
                                local.editor_sample_output =
                                    Some(format!("Invalid sample JSON: {e}"));
                            }
                        }
                    }
                    if let Some(ref out) = local.editor_sample_output {
                        ui.monospace(out);
                    }
                });

            if let Some(ref err) = local.editor_error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).color(tokens.status_danger));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(styled_button("Save", ButtonVariant::Primary, tokens))
                    .clicked()
                {
                    match validate_profile(prof) {
                        Ok(()) => {
                            let c = ctrl.clone();
                            let p_clone = prof.clone();
                            let new_key = if local.editor_api_key.trim().is_empty() {
                                None
                            } else {
                                Some(local.editor_api_key.clone())
                            };
                            let del_key = local.editor_delete_key;
                            rt.spawn(async move {
                                if let Err(e) =
                                    c.save_provider_profile(p_clone, new_key, del_key).await
                                {
                                    let d = e.details();
                                    c.push_notification(
                                        NotificationLevel::Error,
                                        "Save Provider",
                                        &d.user_message,
                                        ErrorAction::OpenProviders,
                                    );
                                }
                            });
                            local.editor_api_key.clear();
                            local.editor_error = None;
                        }
                        Err(e) => {
                            local.editor_error = Some(e.details().user_message);
                        }
                    }
                }
                if ui
                    .add(styled_button(
                        "Test Connection",
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
                {
                    let c = ctrl.clone();
                    let pid = prof.id.clone();
                    rt.spawn(async move {
                        c.test_provider_connection(&pid).await;
                    });
                }
                if ui
                    .add(styled_button("Cancel", ButtonVariant::Ghost, tokens))
                    .clicked()
                {
                    close_editor = true;
                    local.editor_api_key.clear();
                }
            });
        });

    if close_editor {
        local.editing_profile = None;
    }
}
