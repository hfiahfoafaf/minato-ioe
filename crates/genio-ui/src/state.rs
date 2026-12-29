use std::collections::HashSet;
use std::time::{Duration, Instant};

use genio_application::{ImportPreview, PortableConfigPreview};
use genio_domain::{AnalysisMode, JobState, Language, ProviderProfile};
use genio_telemetry::LogLevel;
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavPage {
    Overview,
    Capture,
    Questions,
    Results,
    History,
    Providers,
    Logs,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultTab {
    QuickBoard,
    Summary,
    PerQuestion,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Appearance,
    Capture,
    Performance,
    Storage,
    Startup,
    About,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Success,
    Info,
    #[allow(dead_code)]
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub level: ToastLevel,
    pub message: String,
    pub created_at: Instant,
    pub ttl: Duration,
    pub persistent: bool,
}

pub enum ShutdownPhase {
    Running,
    ConfirmActiveJobs,
    ShuttingDown {
        started_at: Instant,
        done_rx: oneshot::Receiver<()>,
    },
    ReadyToClose,
}

pub struct UiLocalState {
    pub current_page: NavPage,
    pub sidebar_collapsed: bool,

    // Questions page
    pub question_search: String,
    pub selected_question_idx: usize,
    pub expanded_media_idx: Option<usize>,
    pub selected_analysis_mode: AnalysisMode,
    pub selected_provider_id: String,

    // Results page
    pub result_tab: ResultTab,
    pub selected_result_idx: usize,
    pub confirm_delete_result: bool,
    pub quick_search: String,
    pub quick_filter_review_only: bool,
    pub quick_single_column: bool,
    pub quick_jump_index: Option<usize>,

    // Capture & Import JSON
    pub paste_json_text: String,
    pub import_preview: Option<ImportPreview>,
    pub import_error: Option<String>,
    pub show_last_capture_modal: bool,
    pub custom_browser_input: String,

    // Provider editor
    pub editing_profile: Option<ProviderProfile>,
    pub editor_api_key: String,
    pub editor_show_key: bool,
    pub editor_delete_key: bool,
    pub editor_error: Option<String>,
    pub editor_new_header_k: String,
    pub editor_new_header_v: String,
    pub editor_sample_response_json: String,
    pub editor_sample_output: Option<String>,
    pub duplicate_prompt_id: Option<String>,

    // History filters & pagination
    pub history_search: String,
    pub history_state_filter: Option<JobState>,
    pub history_provider_filter: String,
    pub history_newest_first: bool,
    pub history_page: usize,
    pub history_selected: HashSet<Uuid>,
    pub confirm_clear_history: bool,

    // Logs / Diagnostics
    pub log_search: String,
    pub log_level_filter: Option<LogLevel>,
    pub log_module_filter: String,
    pub log_job_filter: String,
    pub log_bundle_preview: Option<String>,

    // Settings
    pub settings_tab: SettingsTab,
    pub settings_draft: Option<genio_domain::AppConfig>,
    pub settings_status: Option<String>,
    pub portable_import_preview: Option<PortableConfigPreview>,
    pub confirm_delete_all: bool,

    // Toast notifications (max 3 displayed)
    pub toasts: Vec<ToastItem>,
}

impl UiLocalState {
    pub fn push_toast(&mut self, level: ToastLevel, msg: impl Into<String>) {
        let persistent = level == ToastLevel::Error;
        self.toasts.insert(
            0,
            ToastItem {
                level,
                message: msg.into(),
                created_at: Instant::now(),
                ttl: Duration::from_millis(2400),
                persistent,
            },
        );
        self.toasts.truncate(6);
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.push_toast(
            if is_error {
                ToastLevel::Error
            } else {
                ToastLevel::Success
            },
            msg,
        );
    }
}

impl Default for UiLocalState {
    fn default() -> Self {
        Self {
            current_page: NavPage::Overview,
            sidebar_collapsed: false,
            question_search: String::new(),
            selected_question_idx: 0,
            expanded_media_idx: None,
            selected_analysis_mode: AnalysisMode::QuickAnswer,
            selected_provider_id: String::new(),
            result_tab: ResultTab::QuickBoard,
            selected_result_idx: 0,
            confirm_delete_result: false,
            quick_search: String::new(),
            quick_filter_review_only: false,
            quick_single_column: false,
            quick_jump_index: None,
            paste_json_text: String::new(),
            import_preview: None,
            import_error: None,
            show_last_capture_modal: false,
            custom_browser_input: String::new(),
            editing_profile: None,
            editor_api_key: String::new(),
            editor_show_key: false,
            editor_delete_key: false,
            editor_error: None,
            editor_new_header_k: String::new(),
            editor_new_header_v: String::new(),
            editor_sample_response_json: r#"{"data":{"result":{"text":"Sample AI answer"}}}"#
                .into(),
            editor_sample_output: None,
            duplicate_prompt_id: None,
            history_search: String::new(),
            history_state_filter: None,
            history_provider_filter: String::new(),
            history_newest_first: true,
            history_page: 0,
            history_selected: HashSet::new(),
            confirm_clear_history: false,
            log_search: String::new(),
            log_level_filter: None,
            log_module_filter: String::new(),
            log_job_filter: String::new(),
            log_bundle_preview: None,
            settings_tab: SettingsTab::Appearance,
            settings_draft: None,
            settings_status: None,
            portable_import_preview: None,
            confirm_delete_all: false,
            toasts: Vec::new(),
        }
    }
}

pub fn tr(lang: Language, vi: &'static str, en: &'static str) -> &'static str {
    match lang {
        Language::Vi => vi,
        Language::En => en,
    }
}
