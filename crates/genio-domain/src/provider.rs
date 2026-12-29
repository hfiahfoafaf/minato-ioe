use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    GeminiNative,
    OpenAiCompatible,
    CustomRest,
}

impl ProviderKind {
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::GeminiNative => "Gemini Native",
            Self::OpenAiCompatible => "OpenAI-Compatible",
            Self::CustomRest => "Custom REST",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    None,
    Bearer,
    XApiKey,
    GoogleApiKey,
    CustomHeader,
    QueryParam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HttpMethodKind {
    Get,
    #[default]
    Post,
    Put,
    Patch,
}

impl HttpMethodKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StreamFormat {
    #[default]
    None,
    Sse,
    Ndjson,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderCapabilities {
    pub streaming: bool,
    pub json_mode: bool,
    pub json_schema: bool,
    pub model_listing: bool,
    pub usage_reporting: bool,
    pub image_input: bool,
    pub cancellation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub enabled: bool,
    pub is_default: bool,
    pub base_url: String,
    pub path: String,
    pub api_version: Option<String>,
    pub model: String,
    pub display_label: Option<String>,
    pub auth_mode: AuthMode,
    pub secret_ref: Option<String>,
    pub custom_header_name: Option<String>,
    pub query_param_name: Option<String>,
    pub method: HttpMethodKind,
    pub content_type: String,
    pub body_template: Option<String>,
    pub extra_headers: BTreeMap<String, String>,
    pub response_extractor_path: Option<String>,
    pub stream_format: StreamFormat,
    pub connect_timeout_seconds: u64,
    pub total_timeout_seconds: u64,
    pub read_timeout_seconds: u64,
    pub max_retries: u32,
    pub max_concurrency: usize,
    pub max_response_bytes: usize,
    pub max_output_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
    pub send_raw_media: bool,
    pub keep_raw_response: bool,
    pub allow_insecure_http: bool,
    pub last_test_ok: Option<bool>,
    pub last_test_at: Option<DateTime<Utc>>,
    pub last_test_message: Option<String>,
}

impl Default for ProviderProfile {
    fn default() -> Self {
        Self {
            id: "default-gemini".to_string(),
            name: "Gemini Native".to_string(),
            kind: ProviderKind::GeminiNative,
            enabled: true,
            is_default: true,
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            path: "/v1beta/models/{{model}}:generateContent".to_string(),
            api_version: Some("v1beta".to_string()),
            model: "gemini-3.1-flash-lite".to_string(),
            display_label: None,
            auth_mode: AuthMode::GoogleApiKey,
            secret_ref: Some("genio/provider/default-gemini".to_string()),
            custom_header_name: None,
            query_param_name: None,
            method: HttpMethodKind::Post,
            content_type: "application/json".to_string(),
            body_template: None,
            extra_headers: BTreeMap::new(),
            response_extractor_path: None,
            stream_format: StreamFormat::None,
            connect_timeout_seconds: 8,
            total_timeout_seconds: 60,
            read_timeout_seconds: 45,
            max_retries: 2,
            max_concurrency: 1,
            max_response_bytes: 8 * 1024 * 1024,
            max_output_tokens: Some(8192),
            temperature: Some(0.2),
            top_p: None,
            send_raw_media: false,
            keep_raw_response: false,
            allow_insecure_http: false,
            last_test_ok: None,
            last_test_at: None,
            last_test_message: None,
        }
    }
}

impl ProviderProfile {
    /// Returns a sanitized export copy with secret_ref stripped and requires_secret flagged.
    pub fn to_export(&self) -> ExportedProviderProfile {
        ExportedProviderProfile {
            requires_secret: self.auth_mode != AuthMode::None,
            profile: ProviderProfile {
                secret_ref: None,
                last_test_ok: None,
                last_test_at: None,
                last_test_message: None,
                ..self.clone()
            },
        }
    }

    pub fn preview_final_url(&self) -> String {
        let base = self.base_url.trim_end_matches('/');
        let path = self.path.replace("{{model}}", &self.model);
        let normalized_path = if path.is_empty() {
            String::new()
        } else if path.starts_with('/') {
            path
        } else {
            format!("/{path}")
        };
        if base.ends_with("/v1") && normalized_path.starts_with("/v1/") {
            format!("{base}{}", &normalized_path[3..])
        } else {
            format!("{base}{normalized_path}")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedProviderProfile {
    pub requires_secret: bool,
    pub profile: ProviderProfile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineMediaAttachment {
    pub label: String,
    pub mime_type: String,
    pub base64_data: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub questions_json: String,
    pub expect_json: bool,
    #[serde(default)]
    pub response_schema_json: Option<String>,
    #[serde(default)]
    pub media_attachments: Vec<InlineMediaAttachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TokenUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderResponse {
    pub text: String,
    pub status_code: u16,
    pub duration_ms: u64,
    pub usage: Option<TokenUsage>,
    pub model_reported: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderProgress {
    pub bytes_received: usize,
    pub message: String,
    #[serde(default)]
    pub text_delta: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderTestResult {
    pub ok: bool,
    pub status_code: Option<u16>,
    pub duration_ms: u64,
    pub category: String,
    pub safe_message: String,
    pub redacted_preview: Option<String>,
}
