use std::sync::Arc;

use egui::{RichText, ScrollArea};
use genio_application::{AppController, read_clipboard_text, sanitize_pasted_api_key};
use genio_domain::{
    AuthMode, ErrorAction, HttpMethodKind, NotificationLevel, ProviderKind, StreamFormat,
};
use genio_providers::{
    ALLOWED_PLACEHOLDERS, TemplateContext, extract_json_path, render_safe_json_template,
    validate_header_pair, validate_profile,
};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::components::{
    ButtonVariant, accent_bar_card, raised_card_frame, segmented_tab, status_badge, styled_button,
    toggle_switch,
};
use crate::state::{ToastLevel, UiLocalState};
use crate::theme::{SPACE_MD, SPACE_SM, ThemeTokens};

pub fn render_provider_editor(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    local: &mut UiLocalState,
    ctrl: &Arc<AppController>,
    rt: &Handle,
) {
    let mut close_editor = false;
    let mut pending_toast: Option<(ToastLevel, String)> = None;
    let Some(ref mut prof) = local.editing_profile else {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            status_badge(ui, "◉", tokens.accent_primary);
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new("Chưa chọn Profile")
                    .size(16.0)
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Chọn Sửa (Edit) ở cột bên trái hoặc nhấn + Gemini để tạo mới.")
                    .color(tokens.text_secondary),
            );
        });
        return;
    };

    let editor_h = (ui.available_height() - 12.0).clamp(280.0, 560.0);

    ScrollArea::vertical()
        .id_salt("provider_editor_scroll")
        .max_height(editor_h)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Cấu hình Provider").size(16.5).strong());
                status_badge(ui, prof.kind.display_name(), tokens.accent_primary);
            });
            ui.add_space(SPACE_SM);

            // Section 1: Identity & Model
            raised_card_frame(tokens, tokens.border_subtle).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Thông tin chung & Mô hình")
                        .small()
                        .strong()
                        .color(tokens.text_secondary),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Tên Profile:");
                    ui.add(
                        egui::TextEdit::singleline(&mut prof.name).desired_width(f32::INFINITY),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Model ID:   ");
                    ui.add(
                        egui::TextEdit::singleline(&mut prof.model).desired_width(f32::INFINITY),
                    );
                });

                if prof.kind == ProviderKind::GeminiNative {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Model gợi ý:")
                                .small()
                                .color(tokens.text_secondary),
                        );
                        for (model_id, tip) in [
                            (
                                "gemini-3.1-flash-lite",
                                "Nhanh & rẻ nhất (~0.8s, $0.25/$1.50 per 1M tokens) — Khuyên dùng",
                            ),
                            (
                                "gemini-3.5-flash-lite",
                                "Thông minh hơn, JSON gọn (~0.9s, $0.30/$2.50 per 1M tokens)",
                            ),
                            (
                                "gemini-flash-lite-latest",
                                "Tự động dùng bản Flash-Lite mới nhất",
                            ),
                        ] {
                            if segmented_tab(ui, tokens, prof.model == model_id, model_id)
                                .on_hover_text(tip)
                                .clicked()
                            {
                                prof.model = model_id.to_string();
                            }
                        }
                    });
                    if prof.model.to_ascii_lowercase().contains("2.5") {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "! Key AI Studio mới không còn gọi được Gemini 2.5 (HTTP 404). Hãy chọn gemini-3.1-flash-lite hoặc gemini-3.5-flash-lite.",
                            )
                            .small()
                            .color(tokens.status_warning),
                        );
                    }
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    toggle_switch(ui, tokens, &mut prof.enabled, "Kích hoạt");
                    ui.add_space(12.0);
                    toggle_switch(ui, tokens, &mut prof.is_default, "Đặt làm mặc định");
                });
            });

            ui.add_space(SPACE_SM);

            // Section 2: Authentication (OS Keyring)
            raised_card_frame(tokens, tokens.accent_primary.linear_multiply(0.45)).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Xác thực API Key (OS Keyring)")
                            .small()
                            .strong()
                            .color(tokens.text_secondary),
                    );
                    status_badge(ui, "Mã hóa cục bộ", tokens.status_success);
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Kiểu xác thực:");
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
                        .small()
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
                    let mut trigger_paste = false;
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let key_resp = ui.add(
                            egui::TextEdit::singleline(&mut local.editor_api_key)
                                .password(!local.editor_show_key)
                                .desired_width(250.0)
                                .hint_text("Ctrl+V hoặc bấm Dán (để trống nếu giữ key cũ)"),
                        );
                        key_resp.context_menu(|ui| {
                            if ui.button("Dán từ Clipboard (Paste)").clicked() {
                                trigger_paste = true;
                                ui.close();
                            }
                            if !local.editor_api_key.is_empty()
                                && ui.button("Xóa (Clear)").clicked()
                            {
                                local.editor_api_key.clear();
                                ui.close();
                            }
                        });
                        if key_resp.has_focus() {
                            let fallback_paste = ui.input(|i| {
                                let shift_ins =
                                    i.modifiers.shift && i.key_pressed(egui::Key::Insert);
                                let has_paste = i
                                    .events
                                    .iter()
                                    .any(|ev| matches!(ev, egui::Event::Paste(_)));
                                let cmd_v = i.modifiers.command
                                    && i.key_pressed(egui::Key::V)
                                    && !has_paste;
                                shift_ins || cmd_v
                            });
                            if fallback_paste {
                                trigger_paste = true;
                            }
                        }
                        if ui
                            .add(styled_button("Dán Key", ButtonVariant::Secondary, tokens))
                            .on_hover_text("Dán API key trực tiếp từ Clipboard")
                            .clicked()
                        {
                            trigger_paste = true;
                        }
                        if ui
                            .add(styled_button(
                                if local.editor_show_key { "Ẩn" } else { "Hiện" },
                                ButtonVariant::Ghost,
                                tokens,
                            ))
                            .clicked()
                        {
                            local.editor_show_key = !local.editor_show_key;
                        }
                        if !local.editor_api_key.is_empty() && ui.small_button("×").clicked() {
                            local.editor_api_key.clear();
                        }
                    });
                    if trigger_paste {
                        if let Some(raw) = read_clipboard_text() {
                            let cleaned = sanitize_pasted_api_key(&raw);
                            if cleaned.is_empty() {
                                local.editor_error = Some(
                                    "Clipboard chỉ chứa khoảng trắng, không có API key."
                                        .to_string(),
                                );
                            } else {
                                let len = cleaned.len();
                                local.editor_api_key = cleaned;
                                local.editor_delete_key = false;
                                local.editor_error = None;
                                pending_toast = Some((
                                    ToastLevel::Success,
                                    format!("Đã dán API key ({len} ký tự). Nhấn Lưu để áp dụng."),
                                ));
                            }
                        } else {
                            local.editor_error = Some(
                                "Không đọc được văn bản từ Clipboard (hãy copy lại API key rồi thử bấm Dán Key)."
                                    .to_string(),
                            );
                        }
                    }
                    if !local.editor_api_key.trim().is_empty() {
                        let cleaned_len = sanitize_pasted_api_key(&local.editor_api_key).len();
                        ui.label(
                            RichText::new(format!(
                                "✓ Đã nhập key mới ({cleaned_len} ký tự) — nhấn Lưu hoặc Test Connection để lưu vào Keyring."
                            ))
                            .small()
                            .color(tokens.status_success),
                        );
                    }
                    ui.checkbox(&mut local.editor_delete_key, "Xóa key đã lưu khi bấm Lưu");
                }
            });

            ui.add_space(SPACE_SM);

            // Section 3: Advanced Endpoint & Reliability
            egui::CollapsingHeader::new(
                RichText::new("Endpoint & Độ tin cậy nâng cao").strong(),
            )
            .default_open(prof.kind == ProviderKind::CustomRest)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Base URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut prof.base_url)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Path:    ");
                    ui.add(egui::TextEdit::singleline(&mut prof.path).desired_width(f32::INFINITY));
                });
                ui.label(
                    RichText::new(format!("Final URL: {}", prof.preview_final_url()))
                        .monospace()
                        .small()
                        .color(tokens.text_disabled),
                );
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

                if prof.kind == ProviderKind::CustomRest {
                    ui.horizontal(|ui| {
                        ui.label("HTTP Method:");
                        for m in [
                            HttpMethodKind::Get,
                            HttpMethodKind::Post,
                            HttpMethodKind::Put,
                            HttpMethodKind::Patch,
                        ] {
                            if segmented_tab(ui, tokens, prof.method == m, m.as_str()).clicked() {
                                prof.method = m;
                            }
                        }
                    });
                }

                ui.horizontal(|ui| {
                    ui.label("Stream format:");
                    for (sf, label) in [
                        (StreamFormat::None, "None"),
                        (StreamFormat::Sse, "SSE"),
                        (StreamFormat::Ndjson, "NDJSON"),
                    ] {
                        if segmented_tab(ui, tokens, prof.stream_format == sf, label).clicked() {
                            prof.stream_format = sf;
                        }
                    }
                });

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
                ui.label(RichText::new("Extra Headers").small().strong());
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
                    if ui.small_button("+ Add").clicked() {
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
                        RichText::new("Custom REST Body Template (Whitelisted AST)")
                            .small()
                            .strong(),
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

                    let mut ext = prof.response_extractor_path.clone().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label("Extractor path:");
                        ui.add(
                            egui::TextEdit::singleline(&mut ext)
                                .hint_text("e.g. data.result.text"),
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
                }
            });

            if let Some(ref err) = local.editor_error {
                ui.add_space(SPACE_SM);
                accent_bar_card(ui, tokens, tokens.status_danger, |ui| {
                    ui.label(RichText::new(err).color(tokens.status_danger));
                });
            }

            ui.add_space(SPACE_MD);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(styled_button("Lưu cấu hình", ButtonVariant::Primary, tokens))
                    .clicked()
                {
                    match validate_profile(prof) {
                        Ok(()) => {
                            let c = ctrl.clone();
                            let p_clone = prof.clone();
                            let cleaned_key = sanitize_pasted_api_key(&local.editor_api_key);
                            let new_key = if cleaned_key.is_empty() {
                                None
                            } else {
                                Some(cleaned_key)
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
                            pending_toast = Some((
                                ToastLevel::Success,
                                "Đã lưu cấu hình provider.".to_string(),
                            ));
                        }
                        Err(e) => {
                            local.editor_error = Some(e.details().user_message);
                        }
                    }
                }
                if ui
                    .add(styled_button(
                        "Lưu & Test Connection",
                        ButtonVariant::Secondary,
                        tokens,
                    ))
                    .clicked()
                {
                    match validate_profile(prof) {
                        Ok(()) => {
                            let c = ctrl.clone();
                            let p_clone = prof.clone();
                            let pid = prof.id.clone();
                            let cleaned_key = sanitize_pasted_api_key(&local.editor_api_key);
                            let new_key = if cleaned_key.is_empty() {
                                None
                            } else {
                                Some(cleaned_key)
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
                                    return;
                                }
                                c.test_provider_connection(&pid).await;
                            });
                            local.editor_api_key.clear();
                            local.editor_error = None;
                            pending_toast = Some((
                                ToastLevel::Info,
                                "Đang lưu & kiểm tra kết nối provider...".to_string(),
                            ));
                        }
                        Err(e) => {
                            local.editor_error = Some(e.details().user_message);
                        }
                    }
                }
                if ui
                    .add(styled_button("Đóng", ButtonVariant::Ghost, tokens))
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
    if let Some((lvl, msg)) = pending_toast {
        local.push_toast(lvl, msg);
    }
}
