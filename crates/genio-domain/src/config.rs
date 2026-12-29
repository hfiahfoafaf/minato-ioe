use serde::{Deserialize, Serialize};

use crate::provider::ProviderProfile;

pub const CURRENT_CONFIG_VERSION: u32 = 7;

fn default_true() -> bool {
    true
}

pub fn default_allowed_ioe_domains() -> Vec<String> {
    vec![
        "ioe.vn".to_string(),
        "api-edu.go.vn".to_string(),
        "go.vn".to_string(),
        "vtconline.vn".to_string(),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Vi,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisMode {
    #[default]
    QuickAnswer,
    Explain,
    DeepReview,
}

impl AnalysisMode {
    pub fn label_vi(&self) -> &'static str {
        match self {
            Self::QuickAnswer => "Đáp án nhanh",
            Self::Explain => "Giải thích ngắn",
            Self::DeepReview => "Phân tích sâu",
        }
    }

    pub fn label_en(&self) -> &'static str {
        match self {
            Self::QuickAnswer => "Quick Answer",
            Self::Explain => "Explain",
            Self::DeepReview => "Deep Review",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSectionConfig {
    pub language: Language,
    pub theme: ThemeMode,
    pub ui_scale: f32,
    pub reduce_motion: bool,
    pub start_on_login: bool,
    /// Legacy v1-v5 key kept deserializable for lossless migration to `start_on_login`.
    #[serde(default, skip_serializing)]
    pub start_with_windows: Option<bool>,
    pub start_minimized: bool,
    pub low_resource_mode: bool,
}

impl Default for AppSectionConfig {
    fn default() -> Self {
        Self {
            language: Language::Vi,
            theme: ThemeMode::Dark,
            ui_scale: 1.0,
            reduce_motion: false,
            start_on_login: false,
            start_with_windows: None,
            start_minimized: false,
            low_resource_mode: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSectionConfig {
    pub history_limit: usize,
    pub cache_limit_mb: usize,
    pub raw_payload_retention: bool,
}

impl Default for StorageSectionConfig {
    fn default() -> Self {
        Self {
            history_limit: 500,
            cache_limit_mb: 256,
            raw_payload_retention: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueSectionConfig {
    pub capacity: usize,
    pub active_jobs: usize,
    pub max_parallel_batches: usize,
    pub dedup_window_seconds: u64,
}

impl Default for QueueSectionConfig {
    fn default() -> Self {
        Self {
            capacity: 10,
            active_jobs: 1,
            max_parallel_batches: 3,
            dedup_window_seconds: 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureSectionConfig {
    pub browser: String,
    #[serde(default)]
    pub custom_browser_path: Option<String>,
    pub use_dedicated_profile: bool,
    pub auto_close_browser_on_exit: bool,
    #[serde(default = "default_true")]
    pub auto_listen_on_startup: bool,
    #[serde(default = "default_true")]
    pub auto_analyze_on_capture: bool,
    #[serde(default = "default_true")]
    pub auto_show_results_on_capture: bool,
    #[serde(default = "default_true")]
    pub browser_popup_enabled: bool,
    pub max_payload_mb: usize,
    pub allowed_domains: Vec<String>,
    pub target_url: String,
}

impl Default for CaptureSectionConfig {
    fn default() -> Self {
        Self {
            browser: "auto".to_string(),
            custom_browser_path: None,
            use_dedicated_profile: true,
            auto_close_browser_on_exit: false,
            auto_listen_on_startup: true,
            auto_analyze_on_capture: true,
            auto_show_results_on_capture: true,
            browser_popup_enabled: true,
            max_payload_mb: 10,
            allowed_domains: default_allowed_ioe_domains(),
            target_url: "https://ioe.vn/trang-chu".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisSectionConfig {
    pub default_mode: AnalysisMode,
    pub max_batch_input_mb: usize,
    pub max_batch_chars: usize,
    #[serde(default = "default_true")]
    pub repair_malformed_output: bool,
}

impl Default for AnalysisSectionConfig {
    fn default() -> Self {
        Self {
            default_mode: AnalysisMode::Explain,
            max_batch_input_mb: 2,
            max_batch_chars: 24_000,
            repair_malformed_output: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSectionConfig {
    pub connect_timeout_seconds: u64,
    pub request_timeout_seconds: u64,
    pub max_retries: u32,
    pub max_response_mb: usize,
    pub allow_insecure_http: bool,
}

impl Default for NetworkSectionConfig {
    fn default() -> Self {
        Self {
            connect_timeout_seconds: 8,
            request_timeout_seconds: 60,
            max_retries: 2,
            max_response_mb: 8,
            allow_insecure_http: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationConfig {
    pub on_completion: bool,
    pub on_failure: bool,
    pub on_needs_review: bool,
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            on_completion: true,
            on_failure: true,
            on_needs_review: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub config_version: u32,
    pub app: AppSectionConfig,
    pub storage: StorageSectionConfig,
    pub queue: QueueSectionConfig,
    pub capture: CaptureSectionConfig,
    pub analysis: AnalysisSectionConfig,
    pub network: NetworkSectionConfig,
    pub notifications: NotificationConfig,
    pub default_provider_id: Option<String>,
    pub providers: Vec<ProviderProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            app: AppSectionConfig::default(),
            storage: StorageSectionConfig::default(),
            queue: QueueSectionConfig::default(),
            capture: CaptureSectionConfig::default(),
            analysis: AnalysisSectionConfig::default(),
            network: NetworkSectionConfig::default(),
            notifications: NotificationConfig::default(),
            default_provider_id: None,
            providers: Vec::new(),
        }
    }
}

/// Portable configuration export for cross-platform (e.g. Windows -> Linux) migration.
/// Strips all `secret_ref` pointers, transient test outputs, and OS-specific executable paths.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortableConfigExport {
    pub format_version: u32,
    pub stripped_secrets_count: usize,
    pub config: AppConfig,
}

impl AppConfig {
    pub fn to_portable_export(&self) -> PortableConfigExport {
        let mut sanitized = self.clone();
        sanitized.config_version = CURRENT_CONFIG_VERSION;
        sanitized.app.start_with_windows = None;
        sanitized.capture.custom_browser_path = None;

        let mut stripped_secrets_count = 0usize;
        for provider in &mut sanitized.providers {
            if provider.secret_ref.is_some() {
                stripped_secrets_count += 1;
            }
            provider.secret_ref = None;
            provider.last_test_ok = None;
            provider.last_test_at = None;
            provider.last_test_message = None;
        }

        PortableConfigExport {
            format_version: 1,
            stripped_secrets_count,
            config: sanitized,
        }
    }
}
