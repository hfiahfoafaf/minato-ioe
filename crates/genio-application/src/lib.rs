use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use chrono::{Duration as ChronoDuration, Utc};
use genio_ai::{RunAnalysisParams, execute_analysis_job};
use genio_browser::{
    BrowserCandidate, BrowserCapture, BrowserPopupItem, BrowserPopupPair, BrowserPopupState,
    CaptureConfig, ChromiumCdpBrowserAdapter, discover_installed_browsers,
};
use genio_domain::{
    AnalysisMode, AnalysisResultRecord, AppConfig, AppEvent, AppLifecycleState, AuthMode,
    CURRENT_CONFIG_VERSION, CaptureSource, CaptureState, CaptureSummary, CapturedPayload,
    ErrorAction, ExamSnapshot, ExamSummary, GenioError, JobFailureSummary, JobState, JobSummary,
    Notification, NotificationLevel, ParseReport, PortableConfigExport, ProviderProfile,
    ProviderTestResult, ProviderTestSummary, default_allowed_ioe_domains,
};
use genio_parser::{ParserOptions, parse_json_bytes, redact_json_value};
use genio_platform::{
    create_platform_secret_store, set_private_file_permissions, validate_custom_browser_executable,
};
use genio_providers::{ProviderRouter, validate_profile};
use genio_secrets::{SecretError, SecretStore, SecretString};
use genio_storage::{HistoryQuery, StorageHandle};
use genio_telemetry::{LogLevel, RedactedLogStore, redact_text};
use tokio::sync::{Mutex, broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub use genio_platform::{
    AppPaths, SingleInstanceGuard, acquire_single_instance_lock, acquire_single_instance_lock_at,
    is_autostart_enabled, read_clipboard_text, runtime_environment_summary,
    sanitize_pasted_api_key, set_autostart,
};

#[derive(Default)]
pub struct BootstrapOptions {
    pub secrets: Option<Arc<dyn SecretStore>>,
    pub disable_browser_discovery: bool,
}

#[derive(Debug, Clone)]
pub struct UiStateSnapshot {
    pub lifecycle: AppLifecycleState,
    pub secrets_backend_label: String,
    pub secrets_unavailable_reason: Option<String>,
    pub config: AppConfig,
    pub secret_present: HashSet<String>,
    pub capture_state: CaptureState,
    pub capture_feed: Vec<String>,
    pub discovered_browsers: Vec<BrowserCandidate>,
    pub active_capture_session_id: Option<Uuid>,
    pub current_exam: Option<ExamSnapshot>,
    pub current_parse_report: Option<ParseReport>,
    pub current_result: Option<AnalysisResultRecord>,
    pub active_jobs: Vec<JobSummary>,
    pub history: Vec<JobSummary>,
    pub notifications: Vec<Notification>,
    pub last_test_result: Option<(String, ProviderTestResult)>,
    pub duplicate_capture_warning: Option<String>,
    pub last_capture_diagnostics: Option<String>,
    pub db_integrity_status: Option<String>,
    pub queue_capacity: usize,
}

impl Default for UiStateSnapshot {
    fn default() -> Self {
        Self {
            lifecycle: AppLifecycleState::Booting,
            secrets_backend_label: "Secure Key Storage".to_string(),
            secrets_unavailable_reason: None,
            config: AppConfig::default(),
            secret_present: HashSet::new(),
            capture_state: CaptureState::Idle,
            capture_feed: Vec::new(),
            discovered_browsers: Vec::new(),
            active_capture_session_id: None,
            current_exam: None,
            current_parse_report: None,
            current_result: None,
            active_jobs: Vec::new(),
            history: Vec::new(),
            notifications: Vec::new(),
            last_test_result: None,
            duplicate_capture_warning: None,
            last_capture_diagnostics: None,
            db_integrity_status: None,
            queue_capacity: 10,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImportPreview {
    pub redacted_json_pretty: String,
    pub report: Option<ParseReport>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PortableConfigPreview {
    pub summary: String,
    pub provider_count: usize,
    pub stripped_secrets_count: usize,
    pub config: AppConfig,
}

pub struct AppController {
    pub paths: AppPaths,
    pub state: Arc<RwLock<UiStateSnapshot>>,
    pub logs: RedactedLogStore,
    pub secrets: Arc<dyn SecretStore>,
    pub storage: StorageHandle,
    pub router: Arc<ProviderRouter>,
    pub browser: Arc<ChromiumCdpBrowserAdapter>,
    pub events: broadcast::Sender<AppEvent>,
    job_cancels: Arc<Mutex<HashMap<Uuid, CancellationToken>>>,
    job_semaphore: Arc<tokio::sync::Semaphore>,
    shutdown_token: CancellationToken,
}

impl AppController {
    pub async fn bootstrap(
        paths: AppPaths,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Result<Arc<Self>, GenioError> {
        Self::bootstrap_with_options(
            paths,
            BootstrapOptions {
                secrets,
                disable_browser_discovery: false,
            },
        )
        .await
    }

    pub async fn bootstrap_with_options(
        paths: AppPaths,
        options: BootstrapOptions,
    ) -> Result<Arc<Self>, GenioError> {
        paths.ensure_dirs().map_err(|e| GenioError::Config {
            code: "DATA_DIR_FAILED".to_string(),
            user_message: format!(
                "Không thể khởi tạo thư mục dữ liệu ứng dụng ({}).",
                paths.data_dir.display()
            ),
            technical_detail: e.to_string(),
        })?;

        let logs = RedactedLogStore::new(1000);
        let config = load_or_init_config(&paths.config_file, &logs)?;

        let storage = StorageHandle::open(paths.db_file.clone())?;
        let recovered = storage.recover_interrupted_jobs().await.unwrap_or(0);
        if recovered > 0 {
            logs.push(
                LogLevel::Warn,
                "App",
                None,
                &format!("Marked {recovered} unfinished job(s) as Interrupted"),
            );
        }

        let secrets: Arc<dyn SecretStore> =
            options.secrets.unwrap_or_else(create_platform_secret_store);
        let secrets_backend_label = secrets.backend_label().to_string();

        let (secret_present, secrets_unavailable_reason) =
            scan_secret_presence_async(config.providers.clone(), secrets.clone()).await;

        if let Some(ref reason) = secrets_unavailable_reason {
            logs.push(
                LogLevel::Warn,
                "Secrets",
                None,
                &format!("Secure key storage unavailable: {reason}"),
            );
        }

        let router = Arc::new(ProviderRouter::new(
            config.network.connect_timeout_seconds,
            config.network.request_timeout_seconds,
        )?);
        let browser = Arc::new(ChromiumCdpBrowserAdapter::new(logs.clone()));
        let discovered_browsers = if options.disable_browser_discovery {
            Vec::new()
        } else {
            discover_installed_browsers()
        };
        let history = storage
            .query_history(HistoryQuery {
                limit: 50,
                offset: 0,
                ..Default::default()
            })
            .await
            .unwrap_or_default();

        let (events, _) = broadcast::channel(256);

        let queue_capacity = config.queue.capacity.max(1);
        let active_permits = if config.app.low_resource_mode {
            1
        } else {
            config.queue.active_jobs.clamp(1, 3)
        };

        let mut init_state = UiStateSnapshot {
            lifecycle: AppLifecycleState::Booting,
            secrets_backend_label,
            secrets_unavailable_reason,
            config: config.clone(),
            secret_present,
            capture_state: CaptureState::Idle,
            capture_feed: Vec::new(),
            discovered_browsers,
            active_capture_session_id: None,
            current_exam: None,
            current_parse_report: None,
            current_result: None,
            active_jobs: Vec::new(),
            history,
            notifications: Vec::new(),
            last_test_result: None,
            duplicate_capture_warning: None,
            last_capture_diagnostics: None,
            db_integrity_status: None,
            queue_capacity,
        };
        recompute_lifecycle(&mut init_state);
        let lifecycle = init_state.lifecycle;

        if recovered > 0 {
            init_state.notifications.push(Notification {
                id: Uuid::new_v4(),
                level: NotificationLevel::Warning,
                title: "Khôi phục phiên trước".to_string(),
                message: format!(
                    "{recovered} tác vụ đang chạy từ lần trước đã được đánh dấu Interrupted (không tự gửi lại)."
                ),
                action: ErrorAction::OpenDiagnostics,
                timestamp: Utc::now(),
            });
        }

        let controller = Arc::new(Self {
            paths,
            state: Arc::new(RwLock::new(init_state)),
            logs,
            secrets,
            storage,
            router,
            browser,
            events,
            job_cancels: Arc::new(Mutex::new(HashMap::new())),
            job_semaphore: Arc::new(tokio::sync::Semaphore::new(active_permits)),
            shutdown_token: CancellationToken::new(),
        });

        let _ = controller.events.send(AppEvent::AppReady);
        controller.logs.push(
            LogLevel::Info,
            "App",
            None,
            &format!(
                "Minato IOE started in {:?} mode ({})",
                lifecycle,
                runtime_environment_summary()
            ),
        );

        Ok(controller)
    }

    pub fn snapshot(&self) -> UiStateSnapshot {
        self.state.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub async fn retry_secret_store(&self) -> Result<(), GenioError> {
        let providers = self.snapshot().config.providers;
        let (secret_present, unavailable_reason) =
            scan_secret_presence_async(providers, self.secrets.clone()).await;

        let next_lifecycle = if let Ok(mut g) = self.state.write() {
            g.secret_present = secret_present;
            g.secrets_unavailable_reason = unavailable_reason.clone();
            recompute_lifecycle(&mut g);
            Some(g.lifecycle)
        } else {
            None
        };

        if let Some(lc) = next_lifecycle {
            let _ = self.events.send(AppEvent::LifecycleChanged(lc));
        }

        if let Some(reason) = unavailable_reason {
            Err(GenioError::Secret {
                code: "SECRETS_UNAVAILABLE".to_string(),
                user_message:
                    "Kho lưu khóa bảo mật (Secret Service / Keyring) đang bị khóa hoặc không khả dụng. Hãy mở khóa keyring rồi thử lại."
                        .to_string(),
                technical_detail: reason,
            })
        } else {
            Ok(())
        }
    }

    pub fn refresh_discovered_browsers(&self) {
        let mut browsers = discover_installed_browsers();
        let custom_opt = self
            .state
            .read()
            .ok()
            .and_then(|g| g.config.capture.custom_browser_path.clone());
        if let Some(custom_str) = custom_opt
            && !custom_str.trim().is_empty()
            && let Some(cand) = validate_custom_browser_executable(Path::new(custom_str.trim()))
            && !browsers
                .iter()
                .any(|b| b.executable_path == cand.executable_path)
        {
            browsers.insert(0, cand);
        }
        if let Ok(mut g) = self.state.write() {
            g.discovered_browsers = browsers;
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
    }

    pub fn push_notification(
        &self,
        level: NotificationLevel,
        title: &str,
        message: &str,
        action: ErrorAction,
    ) {
        if let Ok(g) = self.state.read() {
            let muted = match level {
                NotificationLevel::Success => !g.config.notifications.on_completion,
                NotificationLevel::Warning => !g.config.notifications.on_needs_review,
                NotificationLevel::Error => !g.config.notifications.on_failure,
                NotificationLevel::Info => false,
            };
            if muted {
                return;
            }
        }
        let notif = Notification {
            id: Uuid::new_v4(),
            level,
            title: title.to_string(),
            message: redact_text(message),
            action,
            timestamp: Utc::now(),
        };
        if let Ok(mut g) = self.state.write() {
            g.notifications.insert(0, notif.clone());
            g.notifications.truncate(30);
        }
        let _ = self.events.send(AppEvent::Notification(notif));
    }

    pub fn preview_import_json(&self, source: CaptureSource, bytes: &[u8]) -> ImportPreview {
        let max_mb = self
            .state
            .read()
            .map(|g| g.config.capture.max_payload_mb)
            .unwrap_or(10);
        let opts = ParserOptions {
            max_payload_bytes: max_mb.max(1) * 1024 * 1024,
        };

        let redacted_json_pretty = match serde_json::from_slice::<serde_json::Value>(bytes) {
            Ok(v) => {
                let (redacted, _) = redact_json_value(&v);
                let pretty = serde_json::to_string_pretty(&redacted).unwrap_or_default();
                if pretty.len() > 24_000 {
                    format!("{}...\n[Truncated preview]", &pretty[..24_000])
                } else {
                    pretty
                }
            }
            Err(_) => "[Không thể parse JSON để preview]".to_string(),
        };

        match parse_json_bytes(bytes, source, Utc::now(), opts) {
            Ok(report) => ImportPreview {
                redacted_json_pretty,
                report: Some(report),
                error_message: None,
            },
            Err(e) => ImportPreview {
                redacted_json_pretty,
                report: None,
                error_message: Some(e.details().user_message),
            },
        }
    }

    pub async fn confirm_import_report(&self, report: ParseReport) -> Result<(), GenioError> {
        let dedup_secs = self
            .state
            .read()
            .map(|g| g.config.queue.dedup_window_seconds)
            .unwrap_or(300);
        let since = Utc::now() - ChronoDuration::seconds(dedup_secs as i64);
        let dup = self
            .storage
            .find_recent_exam_by_hash(report.snapshot.payload_hash.clone(), since)
            .await?;

        self.storage
            .save_exam_snapshot(report.snapshot.clone())
            .await?;

        let dup_msg = dup.map(|_| {
            "Payload này trùng với một lần capture gần đây — đã tự động nạp đáp án nếu có."
                .to_string()
        });
        let cached_result = if dup.is_some() {
            self.storage
                .find_latest_result_by_payload_hash(report.snapshot.payload_hash.clone())
                .await
                .unwrap_or(None)
        } else {
            None
        };

        let summary = ExamSummary {
            exam_id: report.snapshot.id,
            title: report.snapshot.title.clone(),
            question_count: report.snapshot.questions.len(),
            warning_count: report.snapshot.warnings.len(),
            payload_hash: report.snapshot.payload_hash.clone(),
        };

        if let Ok(mut g) = self.state.write() {
            g.current_exam = Some(report.snapshot.clone());
            g.current_parse_report = Some(report);
            g.duplicate_capture_warning = dup_msg;
            g.current_result = cached_result;
        }
        let _ = self.events.send(AppEvent::QuestionsNormalized(summary));
        Ok(())
    }

    pub fn clear_current_exam(&self) {
        if let Ok(mut g) = self.state.write() {
            g.current_exam = None;
            g.current_parse_report = None;
            g.duplicate_capture_warning = None;
        }
    }

    pub fn export_portable_config_json(&self) -> Result<String, GenioError> {
        let export = self.snapshot().config.to_portable_export();
        serde_json::to_string_pretty(&export).map_err(|e| GenioError::Config {
            code: "CONFIG_EXPORT_FAILED".to_string(),
            user_message: "Không thể xuất cấu hình di động.".to_string(),
            technical_detail: e.to_string(),
        })
    }

    pub fn preview_portable_config_import(
        &self,
        raw: &str,
    ) -> Result<PortableConfigPreview, GenioError> {
        let (mut cfg, stripped_count) = if let Ok(portable) =
            serde_json::from_str::<PortableConfigExport>(raw)
        {
            (portable.config, portable.stripped_secrets_count)
        } else if let Ok(mut toml_cfg) = toml::from_str::<AppConfig>(raw) {
            let export = toml_cfg.to_portable_export();
            toml_cfg = export.config;
            (toml_cfg, export.stripped_secrets_count)
        } else {
            return Err(GenioError::Config {
                code: "PORTABLE_IMPORT_INVALID".to_string(),
                user_message: "File cấu hình không đúng định dạng Portable JSON hoặc config.toml."
                    .to_string(),
                technical_detail: "failed parsing PortableConfigExport JSON and AppConfig TOML"
                    .to_string(),
            });
        };

        if cfg.app.start_with_windows == Some(true) {
            cfg.app.start_on_login = true;
        }
        cfg.app.start_with_windows = None;
        cfg.capture.custom_browser_path = None;
        for provider in &mut cfg.providers {
            provider.secret_ref = Some(format!("genio/provider/{}", provider.id));
            provider.last_test_ok = None;
            provider.last_test_at = None;
            provider.last_test_message = None;
        }
        cfg.config_version = CURRENT_CONFIG_VERSION;

        let provider_count = cfg.providers.len();
        let summary = format!(
            "Sẵn sàng nhập cấu hình ({provider_count} AI provider, {stripped_count} khóa API đã được tách bỏ để nhập lại an toàn trong Secret Service)."
        );
        Ok(PortableConfigPreview {
            summary,
            provider_count,
            stripped_secrets_count: stripped_count,
            config: cfg,
        })
    }

    pub async fn apply_portable_config_import(
        &self,
        preview: PortableConfigPreview,
    ) -> Result<(), GenioError> {
        if self.paths.config_file.exists() {
            let ts = Utc::now().format("%Y%m%d%H%M%S");
            let backup = self
                .paths
                .config_file
                .with_extension(format!("toml.bak-import-{ts}"));
            let _ = std::fs::copy(&self.paths.config_file, backup);
        }
        self.save_config(preview.config).await
    }

    pub async fn save_config(&self, mut new_cfg: AppConfig) -> Result<(), GenioError> {
        let prev_autostart = self.snapshot().config.app.start_on_login;
        new_cfg.config_version = CURRENT_CONFIG_VERSION;
        new_cfg.app.start_with_windows = None;
        save_config_atomic(&self.paths.config_file, &new_cfg)?;

        if new_cfg.app.start_on_login != prev_autostart
            && let Err(e) = set_autostart(&self.paths, new_cfg.app.start_on_login)
        {
            self.logs.push(
                LogLevel::Warn,
                "Platform",
                None,
                &format!("Failed to update desktop autostart entry: {e}"),
            );
        }

        let (secret_present, unavailable_reason) =
            scan_secret_presence_async(new_cfg.providers.clone(), self.secrets.clone()).await;

        if let Ok(mut g) = self.state.write() {
            g.config = new_cfg;
            g.secret_present = secret_present;
            g.secrets_unavailable_reason = unavailable_reason;
            recompute_lifecycle(&mut g);
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(())
    }

    pub async fn save_provider_profile(
        &self,
        mut profile: ProviderProfile,
        new_secret: Option<String>,
        delete_secret: bool,
    ) -> Result<(), GenioError> {
        validate_profile(&profile)?;
        if profile.id.trim().is_empty() {
            profile.id = format!("prof-{}", &Uuid::new_v4().to_string()[..8]);
        }
        let secret_ref = format!("genio/provider/{}", profile.id);
        profile.secret_ref = Some(secret_ref.clone());

        if delete_secret {
            let store = self.secrets.clone();
            let sref = secret_ref.clone();
            let _ = tokio::task::spawn_blocking(move || store.delete(&sref)).await;
        } else if let Some(raw_key) = new_secret
            && !raw_key.trim().is_empty()
        {
            let store = self.secrets.clone();
            let sref = secret_ref.clone();
            let trimmed = raw_key.trim().to_string();
            let set_res =
                tokio::task::spawn_blocking(move || store.set(&sref, SecretString::new(trimmed)))
                    .await
                    .map_err(|e| GenioError::Secret {
                        code: "VAULT_TASK_JOIN_FAILED".to_string(),
                        user_message: "Không thể truy cập dịch vụ lưu khóa bảo mật.".to_string(),
                        technical_detail: e.to_string(),
                    })?;

            if let Err(e) = set_res {
                if e.is_unavailable()
                    && let Ok(mut g) = self.state.write()
                {
                    g.secrets_unavailable_reason = Some(e.to_string());
                    recompute_lifecycle(&mut g);
                }
                let user_message = if e.is_unavailable() {
                    "Kho lưu khóa bảo mật đang bị khóa hoặc không khả dụng. Hãy mở khóa keyring rồi thử lại."
                } else {
                    "Không thể lưu API key vào kho lưu khóa bảo mật."
                };
                return Err(GenioError::Secret {
                    code: if e.is_unavailable() {
                        "SECRETS_UNAVAILABLE".to_string()
                    } else {
                        "VAULT_SET_FAILED".to_string()
                    },
                    user_message: user_message.to_string(),
                    technical_detail: e.to_string(),
                });
            }
        }

        let mut cfg = self.snapshot().config;
        if profile.is_default {
            for p in &mut cfg.providers {
                p.is_default = false;
            }
            cfg.default_provider_id = Some(profile.id.clone());
        }
        if let Some(existing) = cfg.providers.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            if cfg.providers.is_empty() {
                profile.is_default = true;
                cfg.default_provider_id = Some(profile.id.clone());
            }
            cfg.providers.push(profile);
        }

        self.save_config(cfg).await
    }

    pub async fn delete_provider_profile(&self, profile_id: &str) -> Result<(), GenioError> {
        let mut cfg = self.snapshot().config;
        if let Some(pos) = cfg.providers.iter().position(|p| p.id == profile_id) {
            let removed = cfg.providers.remove(pos);
            if let Some(sref) = removed.secret_ref {
                let store = self.secrets.clone();
                let _ = tokio::task::spawn_blocking(move || store.delete(&sref)).await;
            }
            if cfg.default_provider_id.as_deref() == Some(profile_id) {
                cfg.default_provider_id = cfg.providers.first().map(|p| p.id.clone());
                if let Some(first) = cfg.providers.first_mut() {
                    first.is_default = true;
                }
            }
            self.save_config(cfg).await?;
        }
        Ok(())
    }

    pub async fn set_default_provider(&self, profile_id: &str) -> Result<(), GenioError> {
        let mut cfg = self.snapshot().config;
        let mut found = false;
        for p in &mut cfg.providers {
            if p.id == profile_id {
                p.is_default = true;
                found = true;
            } else {
                p.is_default = false;
            }
        }
        if found {
            cfg.default_provider_id = Some(profile_id.to_string());
            self.save_config(cfg).await?;
        }
        Ok(())
    }

    pub async fn duplicate_provider_profile(
        &self,
        profile_id: &str,
        reuse_secret: bool,
    ) -> Result<(), GenioError> {
        let snap = self.snapshot();
        let Some(orig) = snap.config.providers.iter().find(|p| p.id == profile_id) else {
            return Ok(());
        };
        let mut copy = orig.clone();
        copy.id = format!("prof-{}", &Uuid::new_v4().to_string()[..8]);
        copy.name = format!("{} (Copy)", orig.name);
        copy.is_default = false;
        copy.last_test_ok = None;
        copy.last_test_at = None;
        copy.last_test_message = None;

        let new_secret = if reuse_secret && let Some(sref) = orig.secret_ref.clone() {
            let store = self.secrets.clone();
            tokio::task::spawn_blocking(move || store.get(&sref))
                .await
                .ok()
                .and_then(Result::ok)
                .map(|sec| sec.expose().to_string())
        } else {
            None
        };
        copy.secret_ref = Some(format!("genio/provider/{}", copy.id));
        self.save_provider_profile(copy, new_secret, false).await
    }

    pub async fn test_provider_connection(&self, profile_id: &str) -> ProviderTestResult {
        let profile = {
            let snap = self.snapshot();
            snap.config
                .providers
                .into_iter()
                .find(|p| p.id == profile_id)
        };
        let Some(profile) = profile else {
            return ProviderTestResult {
                ok: false,
                status_code: None,
                duration_ms: 0,
                category: "NOT_FOUND".to_string(),
                safe_message: "Không tìm thấy profile đã chọn.".to_string(),
                redacted_preview: None,
            };
        };

        let cancel = self.shutdown_token.child_token();
        let res = match self
            .router
            .test_connection(&profile, &self.secrets, cancel)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let d = e.details();
                ProviderTestResult {
                    ok: false,
                    status_code: None,
                    duration_ms: 0,
                    category: d.code,
                    safe_message: d.user_message,
                    redacted_preview: Some(d.technical_detail),
                }
            }
        };

        if let Ok(mut g) = self.state.write() {
            g.last_test_result = Some((profile_id.to_string(), res.clone()));
            if let Some(p) = g.config.providers.iter_mut().find(|p| p.id == profile_id) {
                p.last_test_ok = Some(res.ok);
                p.last_test_at = Some(Utc::now());
                p.last_test_message = Some(res.safe_message.clone());
            }
        }
        let _ = save_config_atomic(&self.paths.config_file, &self.snapshot().config);
        let _ = self
            .events
            .send(AppEvent::ProviderTestFinished(ProviderTestSummary {
                profile_id: profile_id.to_string(),
                ok: res.ok,
                status_code: res.status_code,
                duration_ms: res.duration_ms,
                category: res.category.clone(),
                safe_message: res.safe_message.clone(),
                redacted_preview: res.redacted_preview.clone(),
            }));
        res
    }

    pub async fn start_analysis(
        self: &Arc<Self>,
        exam: ExamSnapshot,
        profile_id: &str,
        mode: AnalysisMode,
    ) -> Result<Uuid, GenioError> {
        let snap = self.snapshot();
        if snap.active_jobs.len() >= snap.queue_capacity {
            return Err(GenioError::Validation {
                code: "QUEUE_FULL".to_string(),
                user_message: "Hàng đợi phân tích đã đầy. Hãy chờ hoàn tất hoặc hủy bớt job."
                    .to_string(),
                technical_detail: format!("active_jobs >= {}", snap.queue_capacity),
            });
        }

        let profile = snap
            .config
            .providers
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(|| GenioError::Validation {
                code: "PROVIDER_NOT_FOUND".to_string(),
                user_message: "Chưa chọn provider hợp lệ để phân tích.".to_string(),
                technical_detail: format!("missing profile {profile_id}"),
            })?;

        if !profile.enabled {
            return Err(GenioError::Validation {
                code: "PROVIDER_DISABLED".to_string(),
                user_message: "Provider đang bị tắt.".to_string(),
                technical_detail: format!("disabled profile {profile_id}"),
            });
        }

        let job_id = Uuid::new_v4();
        let job_summary = JobSummary {
            job_id,
            exam_id: exam.id,
            exam_title: exam.title.clone(),
            provider_profile_id: profile.id.clone(),
            provider_name: profile.name.clone(),
            mode,
            state: JobState::Queued,
            created_at: Utc::now(),
            duration_ms: None,
        };

        if let Ok(mut g) = self.state.write() {
            g.active_jobs.push(job_summary.clone());
        }
        let _ = self.events.send(AppEvent::JobQueued(job_summary));

        let cancel = self.shutdown_token.child_token();
        self.job_cancels.lock().await.insert(job_id, cancel.clone());

        let ctrl = Arc::clone(self);
        let max_batch_chars = snap.config.analysis.max_batch_chars;
        let max_parallel_batches = if snap.config.app.low_resource_mode {
            1
        } else {
            snap.config.queue.max_parallel_batches
        };
        let history_limit = snap.config.storage.history_limit;
        let repair_malformed = snap.config.analysis.repair_malformed_output;
        let popup_enabled = snap.config.capture.browser_popup_enabled;
        let exam_for_popup = exam.clone();
        let target_exam_id = exam.id;

        tokio::spawn(async move {
            let _permit = ctrl.job_semaphore.acquire().await;
            let (partial_tx, partial_task) = if popup_enabled {
                let (ptx, mut prx) =
                    mpsc::unbounded_channel::<Vec<genio_domain::ValidatedAnswerItem>>();
                let mut live_state = build_popup_solving_state(&exam_for_popup, &profile.model);
                let browser_ref = ctrl.browser.clone();
                let state_ref = ctrl.state.clone();
                let model_label = profile.model.clone();
                let handle = tokio::spawn(async move {
                    while let Some(batch_items) = prx.recv().await {
                        let still_current = state_ref
                            .read()
                            .ok()
                            .and_then(|g| g.current_exam.as_ref().map(|e| e.id))
                            == Some(target_exam_id);
                        if !still_current {
                            continue;
                        }
                        let mut updated = false;
                        for v in batch_items {
                            if let Some(slot) = live_state.items.iter_mut().find(|i| {
                                i.question_id == v.question_id || i.index == v.question_index + 1
                            }) {
                                slot.answer = v
                                    .suggested_answer_display
                                    .clone()
                                    .unwrap_or_else(|| "[Chưa có đáp án]".to_string());
                                slot.note = v.explanation.clone();
                                slot.warning = v.warnings.join(" • ");
                                slot.valid =
                                    v.validation_status == genio_domain::ValidationStatus::Valid;
                                slot.pairs = v
                                    .pairs
                                    .iter()
                                    .map(|p| BrowserPopupPair {
                                        left: p.left.clone(),
                                        right: p.right.clone(),
                                    })
                                    .collect();
                                updated = true;
                            }
                        }
                        if updated {
                            let total = live_state.items.len().max(1);
                            let done = live_state
                                .items
                                .iter()
                                .filter(|i| !i.answer.is_empty() || !i.pairs.is_empty())
                                .count();
                            live_state.progress_pct = ((done * 100) / total).min(99) as u8;
                            live_state.subtitle =
                                format!("Đang giải live {done}/{total} câu ({model_label})...");
                            browser_ref.set_popup_state(Some(live_state.clone()));
                        }
                    }
                });
                (Some(ptx), Some(handle))
            } else {
                (None, None)
            };

            let res = execute_analysis_job(
                RunAnalysisParams {
                    job_id,
                    exam,
                    profile,
                    mode,
                    max_batch_chars,
                    max_parallel_batches,
                    history_limit,
                    repair_malformed,
                    partial_tx,
                },
                ctrl.router.clone(),
                ctrl.secrets.clone(),
                ctrl.storage.clone(),
                ctrl.logs.clone(),
                ctrl.events.clone(),
                cancel,
            )
            .await;

            if let Some(pt) = partial_task {
                let _ = pt.await;
            }

            ctrl.job_cancels.lock().await.remove(&job_id);
            let mut is_current_exam = true;
            if let Ok(mut g) = ctrl.state.write() {
                g.active_jobs.retain(|j| j.job_id != job_id);
                is_current_exam = g.current_exam.as_ref().map(|e| e.id) == Some(target_exam_id);
                if is_current_exam && let Ok(ref record) = res {
                    g.current_result = Some(record.clone());
                }
            }
            if popup_enabled && is_current_exam {
                match &res {
                    Ok(record) => {
                        ctrl.browser.set_popup_state(Some(build_popup_ready_state(
                            Some(&exam_for_popup),
                            record,
                        )));
                    }
                    Err(e) => {
                        let d = e.details();
                        if d.code != "CANCELLED" {
                            ctrl.browser.set_popup_state(Some(BrowserPopupState {
                                exam_key: exam_for_popup.id.to_string(),
                                status: "error".to_string(),
                                title: "Lỗi giải AI".to_string(),
                                subtitle: d.user_message,
                                shared_passage: exam_for_popup
                                    .shared_context_text()
                                    .unwrap_or_default(),
                                progress_pct: 0,
                                items: Vec::new(),
                            }));
                        }
                    }
                }
            }
            if let Ok(hist) = ctrl
                .storage
                .query_history(HistoryQuery {
                    limit: 50,
                    offset: 0,
                    ..Default::default()
                })
                .await
                && let Ok(mut g) = ctrl.state.write()
            {
                g.history = hist;
            }

            match res {
                Ok(record) => {
                    if record.needs_review {
                        ctrl.push_notification(
                            NotificationLevel::Warning,
                            "Cần kiểm tra lại",
                            "Một số câu hỏi chưa có đáp án khớp lựa chọn (Needs review).",
                            ErrorAction::None,
                        );
                    } else {
                        ctrl.push_notification(
                            NotificationLevel::Success,
                            "Phân tích hoàn tất",
                            &format!("Đã phân tích {} câu hỏi.", record.items.len()),
                            ErrorAction::None,
                        );
                    }
                }
                Err(e) => {
                    let d = e.details();
                    if d.code != "CANCELLED" {
                        let _ = ctrl.events.send(AppEvent::JobFailed(JobFailureSummary {
                            job_id,
                            error_code: d.code,
                            safe_message: d.user_message.clone(),
                            action: d.action,
                        }));
                        ctrl.push_notification(
                            NotificationLevel::Error,
                            "Phân tích thất bại",
                            &d.user_message,
                            d.action,
                        );
                    }
                }
            }
        });

        Ok(job_id)
    }

    pub async fn cancel_job(&self, job_id: Uuid) {
        if let Some(tok) = self.job_cancels.lock().await.get(&job_id) {
            tok.cancel();
        }
    }

    async fn cancel_stale_jobs_for_new_exam(&self, new_payload_hash: &str) {
        let stale_ids: Vec<Uuid> = {
            let snap = self.snapshot();
            let same_exam = snap
                .current_exam
                .as_ref()
                .is_some_and(|e| e.payload_hash == new_payload_hash);
            if same_exam {
                Vec::new()
            } else {
                snap.active_jobs.iter().map(|j| j.job_id).collect()
            }
        };
        if !stale_ids.is_empty() {
            let guard = self.job_cancels.lock().await;
            for id in stale_ids {
                if let Some(tok) = guard.get(&id) {
                    tok.cancel();
                }
            }
        }
    }

    pub async fn load_result_into_view(&self, job_id: Uuid) -> Result<(), GenioError> {
        if let Some(rec) = self.storage.load_result(job_id).await? {
            let exam = self.storage.load_exam_snapshot(rec.exam_id).await?;
            if let Ok(mut g) = self.state.write() {
                g.current_result = Some(rec);
                if let Some(e) = exam {
                    g.current_exam = Some(e);
                }
            }
            let _ = self.events.send(AppEvent::ConfigChanged);
        }
        Ok(())
    }

    pub async fn mark_item_reviewed(
        &self,
        job_id: Uuid,
        question_id: &str,
        reviewed: bool,
    ) -> Result<(), GenioError> {
        self.storage
            .mark_item_reviewed(job_id, question_id.to_string(), reviewed)
            .await?;
        if let Ok(mut g) = self.state.write()
            && let Some(ref mut res) = g.current_result
            && res.job_id == job_id
            && let Some(item) = res.items.iter_mut().find(|i| i.question_id == question_id)
        {
            item.reviewed = reviewed;
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(())
    }

    pub async fn refresh_history(&self, query: HistoryQuery) -> Result<(), GenioError> {
        let list = self.storage.query_history(query).await?;
        if let Ok(mut g) = self.state.write() {
            g.history = list;
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(())
    }

    pub async fn delete_job(&self, job_id: Uuid) -> Result<(), GenioError> {
        self.storage.delete_job(job_id).await?;
        if let Ok(mut g) = self.state.write() {
            g.history.retain(|h| h.job_id != job_id);
            if g.current_result
                .as_ref()
                .is_some_and(|r| r.job_id == job_id)
            {
                g.current_result = None;
            }
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(())
    }

    pub async fn delete_jobs_batch(&self, job_ids: Vec<Uuid>) -> Result<usize, GenioError> {
        let count = self.storage.delete_jobs_batch(job_ids.clone()).await?;
        if let Ok(mut g) = self.state.write() {
            let set: HashSet<Uuid> = job_ids.into_iter().collect();
            g.history.retain(|h| !set.contains(&h.job_id));
            if g.current_result
                .as_ref()
                .is_some_and(|r| set.contains(&r.job_id))
            {
                g.current_result = None;
            }
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(count)
    }

    pub async fn rerun_failed_items(
        self: &Arc<Self>,
        result: &AnalysisResultRecord,
        profile_id: &str,
        mode: AnalysisMode,
    ) -> Result<Uuid, GenioError> {
        let failed_ids: HashSet<&str> = result
            .items
            .iter()
            .filter(|i| i.validation_status != genio_domain::ValidationStatus::Valid)
            .map(|i| i.question_id.as_str())
            .collect();
        if failed_ids.is_empty() {
            return Err(GenioError::Validation {
                code: "NO_FAILED_ITEMS".to_string(),
                user_message: "Không có câu hỏi nào cần chạy lại.".to_string(),
                technical_detail: "no failed items".to_string(),
            });
        }
        let Some(mut exam) = self.storage.load_exam_snapshot(result.exam_id).await? else {
            return Err(GenioError::Storage {
                code: "EXAM_NOT_FOUND".to_string(),
                user_message: "Không tìm thấy snapshot bài thi gốc.".to_string(),
                technical_detail: format!("missing exam {}", result.exam_id),
            });
        };
        exam.questions
            .retain(|q| failed_ids.contains(q.id.as_str()));
        exam.id = Uuid::new_v4();
        exam.title = Some(format!(
            "{} (Re-run failed)",
            exam.title.as_deref().unwrap_or("Exam")
        ));
        self.storage.save_exam_snapshot(exam.clone()).await?;
        self.start_analysis(exam, profile_id, mode).await
    }

    pub fn clear_cache(&self) -> Result<usize, GenioError> {
        let mut removed = 0usize;
        if self.paths.cache_dir.exists()
            && let Ok(entries) = std::fs::read_dir(&self.paths.cache_dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if (p.is_file() && std::fs::remove_file(&p).is_ok())
                    || (p.is_dir() && std::fs::remove_dir_all(&p).is_ok())
                {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }

    pub async fn backup_database_now(&self) -> Result<PathBuf, GenioError> {
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let dest = self
            .paths
            .exports_dir
            .join(format!("minato-ioe-backup-{ts}.db"));
        self.storage.backup_to(dest.clone()).await?;
        Ok(dest)
    }

    pub async fn check_db_integrity(&self) -> Result<String, GenioError> {
        let res = self.storage.integrity_check().await?;
        if let Ok(mut g) = self.state.write() {
            g.db_integrity_status = Some(res.clone());
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(res)
    }

    pub async fn clear_history(&self) -> Result<usize, GenioError> {
        let count = self.storage.clear_history().await?;
        if let Ok(mut g) = self.state.write() {
            g.history.clear();
            g.current_result = None;
            g.current_exam = None;
            g.current_parse_report = None;
        }
        let _ = self.events.send(AppEvent::ConfigChanged);
        Ok(count)
    }

    pub async fn delete_all_local_data(&self) -> Result<(), GenioError> {
        let snap = self.snapshot();
        for p in &snap.config.providers {
            if let Some(sref) = p.secret_ref.clone() {
                let store = self.secrets.clone();
                let _ = tokio::task::spawn_blocking(move || store.delete(&sref)).await;
            }
        }
        self.clear_history().await?;
        self.logs.clear();
        let default_cfg = AppConfig::default();
        self.save_config(default_cfg).await?;
        Ok(())
    }

    pub async fn start_browser_capture(self: &Arc<Self>) -> Result<(), GenioError> {
        let snap = self.snapshot();
        let (state_tx, mut state_rx) = mpsc::channel::<CaptureState>(32);
        let (payload_tx, mut payload_rx) = mpsc::channel::<CapturedPayload>(8);

        let popup_enabled = snap.config.capture.browser_popup_enabled;
        if popup_enabled {
            self.browser
                .set_popup_state(Some(BrowserPopupState::default()));
        } else {
            self.browser.set_popup_state(None);
        }

        let cfg = CaptureConfig {
            browser_preference: snap.config.capture.browser.clone(),
            custom_browser_path: snap
                .config
                .capture
                .custom_browser_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            profile_dir: self.paths.browser_profile_dir.clone(),
            target_url: snap.config.capture.target_url.clone(),
            allowed_domains: snap.config.capture.allowed_domains.clone(),
            max_payload_bytes: snap.config.capture.max_payload_mb.max(1) * 1024 * 1024,
            popup_enabled,
        };

        let session = self.browser.start(cfg, state_tx, payload_tx).await?;
        if let Ok(mut g) = self.state.write() {
            g.active_capture_session_id = Some(session.id);
            g.capture_feed.insert(
                0,
                format!(
                    "[{}] Đã mở {} (loopback 127.0.0.1:{})",
                    Utc::now().format("%H:%M:%S"),
                    session.browser_name,
                    session.cdp_port
                ),
            );
        }

        let ctrl_state = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(st) = state_rx.recv().await {
                if let Ok(mut g) = ctrl_state.state.write() {
                    if matches!(st, CaptureState::Stopped | CaptureState::Failed(_)) {
                        g.active_capture_session_id = None;
                    }
                    g.capture_state = st.clone();
                    g.capture_feed.insert(
                        0,
                        format!("[{}] Trạng thái: {:?}", Utc::now().format("%H:%M:%S"), st),
                    );
                    g.capture_feed.truncate(100);
                }
                let _ = ctrl_state.events.send(AppEvent::CaptureStateChanged(st));
            }
        });

        let ctrl_pay = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(payload) = payload_rx.recv().await {
                let source_label = payload
                    .source_url
                    .as_deref()
                    .unwrap_or("browser-cdp")
                    .to_string();
                let snap_cur = ctrl_pay.snapshot();
                let opts = ParserOptions {
                    max_payload_bytes: snap_cur.config.capture.max_payload_mb.max(1) * 1024 * 1024,
                };
                match parse_json_bytes(
                    &payload.raw_bytes,
                    payload.source,
                    payload.captured_at,
                    opts,
                ) {
                    Ok(report) => {
                        let q_count = report.parsed_count;
                        let redacted_count = report.redacted_fields_count;
                        let exam = report.snapshot.clone();
                        let payload_hash = exam.payload_hash.clone();
                        let dedup_secs = snap_cur.config.queue.dedup_window_seconds;
                        let since = Utc::now() - ChronoDuration::seconds(dedup_secs as i64);

                        let dup = ctrl_pay
                            .storage
                            .find_recent_exam_by_hash(payload_hash.clone(), since)
                            .await
                            .ok()
                            .flatten();
                        let cached_result = if dup.is_some() {
                            ctrl_pay
                                .storage
                                .find_latest_result_by_payload_hash(payload_hash.clone())
                                .await
                                .unwrap_or(None)
                        } else {
                            None
                        };
                        let duplicate_detected = dup.is_some();

                        let ready_provider = if cached_result.is_none()
                            && snap_cur.config.capture.auto_analyze_on_capture
                        {
                            find_ready_provider(&snap_cur)
                        } else {
                            None
                        };

                        if snap_cur.config.capture.browser_popup_enabled {
                            if let Some(ref cached) = cached_result {
                                ctrl_pay
                                    .browser
                                    .set_popup_state(Some(build_popup_ready_state(
                                        Some(&exam),
                                        cached,
                                    )));
                            } else if let Some(ref pid) = ready_provider {
                                ctrl_pay
                                    .browser
                                    .set_popup_state(Some(build_popup_solving_state(&exam, pid)));
                            } else {
                                ctrl_pay.browser.set_popup_state(Some(BrowserPopupState {
                                    exam_key: exam.id.to_string(),
                                    status: "error".to_string(),
                                    title: exam
                                        .title
                                        .clone()
                                        .unwrap_or_else(|| "IOE Exam".to_string()),
                                    subtitle:
                                        "Đã bắt đề nhưng chưa cấu hình AI key trong Minato IOE."
                                            .to_string(),
                                    shared_passage: exam.shared_context_text().unwrap_or_default(),
                                    progress_pct: 0,
                                    items: exam
                                        .questions
                                        .iter()
                                        .map(|q| popup_item_from_question(q, exam.game_type, None))
                                        .collect(),
                                }));
                            }
                        }

                        let exam_summary = ExamSummary {
                            exam_id: exam.id,
                            title: exam.title.clone(),
                            question_count: exam.questions.len(),
                            warning_count: exam.warnings.len(),
                            payload_hash: payload_hash.clone(),
                        };

                        let dup_msg = if duplicate_detected {
                            Some(
                                "Payload này trùng với một lần capture gần đây — đã tự động nạp đáp án nếu có."
                                    .to_string(),
                            )
                        } else {
                            None
                        };

                        ctrl_pay.cancel_stale_jobs_for_new_exam(&payload_hash).await;

                        if let Ok(mut g) = ctrl_pay.state.write() {
                            g.current_exam = Some(exam.clone());
                            g.current_parse_report = Some(report);
                            g.duplicate_capture_warning = dup_msg;
                            g.current_result = cached_result.clone();
                            g.last_capture_diagnostics = Some(format!(
                                "Captured {q_count} question(s) from {source_label} (redacted={redacted_count}, duplicate={duplicate_detected})"
                            ));
                            g.capture_feed.insert(
                                0,
                                format!(
                                    "[{}] Bắt được {} câu từ {}",
                                    Utc::now().format("%H:%M:%S"),
                                    q_count,
                                    source_label
                                ),
                            );
                            g.capture_feed.truncate(100);
                        }
                        let _ = ctrl_pay
                            .events
                            .send(AppEvent::QuestionsNormalized(exam_summary));

                        let summary = CaptureSummary {
                            capture_id: payload.capture_id,
                            source: payload.source,
                            payload_hash,
                            captured_at: payload.captured_at,
                            duplicate_detected,
                        };
                        let _ = ctrl_pay.events.send(AppEvent::PayloadCaptured(summary));

                        let storage_bg = ctrl_pay.storage.clone();
                        let exam_bg = exam.clone();
                        tokio::spawn(async move {
                            let _ = storage_bg.save_exam_snapshot(exam_bg).await;
                        });

                        if let Some(pid) = ready_provider {
                            let mode = snap_cur.config.analysis.default_mode;
                            match ctrl_pay.start_analysis(exam, &pid, mode).await {
                                Ok(_) => {
                                    if let Ok(mut g) = ctrl_pay.state.write() {
                                        g.capture_feed.insert(
                                            0,
                                            format!(
                                                "[{}] Tự động phân tích {} câu bằng {}",
                                                Utc::now().format("%H:%M:%S"),
                                                q_count,
                                                pid
                                            ),
                                        );
                                        g.capture_feed.truncate(100);
                                    }
                                    ctrl_pay.push_notification(
                                        NotificationLevel::Success,
                                        "Đã bắt đề thi & đang phân tích",
                                        &format!("Đã nhận {q_count} câu từ IOE và gửi tới AI."),
                                        ErrorAction::None,
                                    );
                                }
                                Err(e) => {
                                    ctrl_pay.push_notification(
                                        NotificationLevel::Error,
                                        "Không thể tự động phân tích",
                                        &e.details().user_message,
                                        e.details().action,
                                    );
                                }
                            }
                        } else if cached_result.is_some() {
                            ctrl_pay.push_notification(
                                NotificationLevel::Success,
                                "Đã nạp đáp án tức thì",
                                &format!(
                                    "Đề {q_count} câu trùng khớp với phiên đã giải — hiển thị ngay."
                                ),
                                ErrorAction::None,
                            );
                        } else if snap_cur.config.capture.auto_analyze_on_capture {
                            ctrl_pay.push_notification(
                                NotificationLevel::Warning,
                                "Đã nhận đề thi từ Browser",
                                "Đã bắt được câu hỏi, nhưng chưa có AI Provider/API key sẵn sàng.",
                                ErrorAction::OpenProviders,
                            );
                        }
                    }
                    Err(e) if is_non_exam_json(&payload.raw_bytes) => {
                        let _ = e;
                        if let Ok(mut g) = ctrl_pay.state.write() {
                            g.capture_feed.insert(
                                0,
                                format!(
                                    "[{}] Bỏ qua endpoint không chứa câu hỏi: {}",
                                    Utc::now().format("%H:%M:%S"),
                                    source_label
                                ),
                            );
                            g.capture_feed.truncate(100);
                        }
                    }
                    Err(e) => {
                        let err_msg = e.details().user_message;
                        let redacted_preview =
                            match serde_json::from_slice::<serde_json::Value>(&payload.raw_bytes) {
                                Ok(v) => {
                                    let (redacted, _) = redact_json_value(&v);
                                    let pretty =
                                        serde_json::to_string_pretty(&redacted).unwrap_or_default();
                                    if pretty.len() > 8_000 {
                                        format!("{}...\n[Truncated]", &pretty[..8_000])
                                    } else {
                                        pretty
                                    }
                                }
                                Err(_) => "[Invalid JSON]".to_string(),
                            };
                        if let Ok(mut g) = ctrl_pay.state.write() {
                            g.last_capture_diagnostics = Some(format!(
                                "Source: {source_label}\nError: {err_msg}\nRedacted preview:\n{redacted_preview}"
                            ));
                            g.capture_feed.insert(
                                0,
                                format!(
                                    "[{}] Payload không hợp lệ ({}): {}",
                                    Utc::now().format("%H:%M:%S"),
                                    source_label,
                                    err_msg
                                ),
                            );
                            g.capture_feed.truncate(100);
                        }
                    }
                }
            }
        });

        Ok(())
    }

    pub async fn stop_browser_capture(&self) {
        self.browser.set_popup_state(None);
        let session_id = self
            .state
            .read()
            .ok()
            .and_then(|g| g.active_capture_session_id);
        if let Some(id) = session_id {
            let _ = self.browser.stop(id).await;
        }
        if let Ok(mut g) = self.state.write() {
            g.active_capture_session_id = None;
            g.capture_state = CaptureState::Stopped;
        }
        let _ = self
            .events
            .send(AppEvent::CaptureStateChanged(CaptureState::Stopped));
    }

    pub async fn open_browser_login_window(&self) -> Result<String, GenioError> {
        self.stop_browser_capture().await;
        let snap = self.snapshot();
        let cfg = CaptureConfig {
            browser_preference: snap.config.capture.browser.clone(),
            custom_browser_path: snap
                .config
                .capture
                .custom_browser_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            profile_dir: self.paths.browser_profile_dir.clone(),
            target_url: snap.config.capture.target_url.clone(),
            allowed_domains: snap.config.capture.allowed_domains.clone(),
            max_payload_bytes: snap.config.capture.max_payload_mb.max(1) * 1024 * 1024,
            popup_enabled: false,
        };
        let browser_name = self.browser.open_login_window(cfg).await?;
        self.push_notification(
            NotificationLevel::Info,
            "Đăng nhập IOE / Google",
            &format!(
                "Đã mở {browser_name} ở chế độ thường (profile riêng). Hãy đăng nhập Google/IOE, đóng cửa sổ đó rồi bấm Bắt đầu lắng nghe."
            ),
            ErrorAction::OpenCapture,
        );
        Ok(browser_name)
    }

    pub async fn shutdown(&self) {
        if let Ok(mut g) = self.state.write() {
            g.lifecycle = AppLifecycleState::ShuttingDown;
        }
        let _ = self
            .events
            .send(AppEvent::LifecycleChanged(AppLifecycleState::ShuttingDown));
        self.shutdown_token.cancel();

        let active_ids: Vec<Uuid> = {
            let guard = self.job_cancels.lock().await;
            guard.keys().copied().collect()
        };
        for id in active_ids {
            let _ = self
                .storage
                .update_job_state(
                    id,
                    JobState::Interrupted,
                    None,
                    Some(Utc::now()),
                    Some("APP_SHUTDOWN".to_string()),
                    Some("Ứng dụng đóng khi job đang chạy.".to_string()),
                )
                .await;
        }

        self.browser.set_popup_state(None);
        let close_browser = self
            .state
            .read()
            .map(|g| g.config.capture.auto_close_browser_on_exit)
            .unwrap_or(false);
        if close_browser {
            self.browser.stop_all().await;
        } else {
            // Stop active capture loop even when leaving user-launched browser tabs open
            let active_session = self
                .state
                .read()
                .ok()
                .and_then(|g| g.active_capture_session_id);
            if let Some(id) = active_session {
                let _ = self.browser.stop(id).await;
            }
        }

        self.storage.shutdown().await;
        if let Ok(mut g) = self.state.write() {
            g.lifecycle = AppLifecycleState::Stopped;
        }
        let _ = self
            .events
            .send(AppEvent::LifecycleChanged(AppLifecycleState::Stopped));
    }
}

fn clean_question_description(q: &genio_domain::Question) -> String {
    let Some(ref desc) = q.description else {
        return String::new();
    };
    if matches!(desc, genio_domain::ContentBlock::Media(_)) {
        return String::new();
    }
    let txt = desc.as_clean_text();
    let trimmed = txt.trim();
    if trimmed.is_empty()
        || trimmed == q.prompt.as_clean_text().trim()
        || matches!(trimmed, "[🔊 Audio]" | "[🖼 Image]" | "[🎬 Video]")
    {
        String::new()
    } else {
        trimmed.to_string()
    }
}

fn popup_item_from_question(
    q: &genio_domain::Question,
    game_type: Option<i64>,
    res: Option<&genio_domain::ValidatedAnswerItem>,
) -> BrowserPopupItem {
    let prompt_clean = q.prompt.as_clean_text();
    let prompt_display = if prompt_clean.trim().is_empty()
        && q.detect_mode(game_type) == genio_domain::QuestionMode::SentenceSort
        && !q.choices.is_empty()
    {
        q.choices
            .iter()
            .map(|c| c.content.as_clean_text())
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    } else {
        prompt_clean
    };
    BrowserPopupItem {
        question_id: q.id.clone(),
        index: q.index + 1,
        prompt: prompt_display,
        answer: res
            .and_then(|it| it.suggested_answer_display.clone())
            .unwrap_or_default(),
        note: res.map(|it| it.explanation.clone()).unwrap_or_default(),
        warning: res.map(|it| it.warnings.join(" • ")).unwrap_or_default(),
        valid: res.is_some_and(|it| it.validation_status == genio_domain::ValidationStatus::Valid),
        kind_label: q.ioe_type_label_for(game_type).to_string(),
        description: clean_question_description(q),
        pairs: res
            .map(|it| {
                it.pairs
                    .iter()
                    .map(|p| BrowserPopupPair {
                        left: p.left.clone(),
                        right: p.right.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        audio_url: q.first_safe_audio_url(),
        image_url: q.first_safe_image_url(),
    }
}

fn build_popup_solving_state(exam: &ExamSnapshot, provider_hint: &str) -> BrowserPopupState {
    BrowserPopupState {
        exam_key: exam.id.to_string(),
        status: "solving".to_string(),
        title: exam
            .title
            .clone()
            .unwrap_or_else(|| format!("IOE ({} câu)", exam.questions.len())),
        subtitle: format!(
            "Đang giải {} câu ({})...",
            exam.questions.len(),
            provider_hint
        ),
        shared_passage: exam.shared_context_text().unwrap_or_default(),
        progress_pct: 5,
        items: exam
            .questions
            .iter()
            .map(|q| popup_item_from_question(q, exam.game_type, None))
            .collect(),
    }
}

fn build_popup_ready_state(
    exam: Option<&ExamSnapshot>,
    res: &AnalysisResultRecord,
) -> BrowserPopupState {
    let q_map: HashMap<&str, &genio_domain::Question> = exam
        .map(|ex| ex.questions.iter().map(|q| (q.id.as_str(), q)).collect())
        .unwrap_or_default();
    let game_type = exam.and_then(|e| e.game_type);
    let valid_n = res
        .items
        .iter()
        .filter(|i| i.validation_status == genio_domain::ValidationStatus::Valid)
        .count();
    BrowserPopupState {
        exam_key: res.exam_id.to_string(),
        status: "ready".to_string(),
        title: res
            .exam_title
            .clone()
            .unwrap_or_else(|| format!("IOE ({} câu)", res.items.len())),
        subtitle: format!(
            "{valid_n}/{} câu ✓ • {} ms • {}",
            res.items.len(),
            res.duration_ms,
            res.model
        ),
        shared_passage: exam
            .and_then(ExamSnapshot::shared_context_text)
            .unwrap_or_default(),
        progress_pct: 100,
        items: res
            .items
            .iter()
            .map(|it| {
                if let Some(q) = q_map.get(it.question_id.as_str()) {
                    let mut item = popup_item_from_question(q, game_type, Some(it));
                    if item.answer.is_empty() && item.pairs.is_empty() {
                        item.answer = "[Chưa có đáp án]".to_string();
                    }
                    item
                } else {
                    BrowserPopupItem {
                        question_id: it.question_id.clone(),
                        index: it.question_index + 1,
                        prompt: String::new(),
                        answer: it
                            .suggested_answer_display
                            .clone()
                            .unwrap_or_else(|| "[Chưa có đáp án]".to_string()),
                        note: it.explanation.clone(),
                        warning: it.warnings.join(" • "),
                        valid: it.validation_status == genio_domain::ValidationStatus::Valid,
                        kind_label: if !it.pairs.is_empty() {
                            "Bài nối cặp".to_string()
                        } else {
                            String::new()
                        },
                        description: String::new(),
                        pairs: it
                            .pairs
                            .iter()
                            .map(|p| BrowserPopupPair {
                                left: p.left.clone(),
                                right: p.right.clone(),
                            })
                            .collect(),
                        audio_url: None,
                        image_url: None,
                    }
                }
            })
            .collect(),
    }
}

fn find_ready_provider(snap: &UiStateSnapshot) -> Option<String> {
    let is_ready = |p: &ProviderProfile| {
        p.enabled && (p.auth_mode == AuthMode::None || snap.secret_present.contains(&p.id))
    };
    if let Some(ref def_id) = snap.config.default_provider_id
        && let Some(p) = snap.config.providers.iter().find(|p| &p.id == def_id)
        && is_ready(p)
    {
        return Some(p.id.clone());
    }
    snap.config
        .providers
        .iter()
        .find(|p| is_ready(p))
        .map(|p| p.id.clone())
}

fn is_non_exam_json(raw_bytes: &[u8]) -> bool {
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(raw_bytes) else {
        return false;
    };
    let Some(obj) = val.as_object() else {
        return false;
    };
    if obj.contains_key("question")
        || obj.contains_key("Question")
        || obj.contains_key("listQuestion")
        || obj.contains_key("list_question")
        || obj.contains_key("questions")
    {
        return false;
    }
    let Some(data) = obj.get("data").and_then(serde_json::Value::as_object) else {
        return obj.contains_key("code") && obj.contains_key("message");
    };
    data.get("game").is_none()
        && data.get("exam").is_none()
        && data.get("info").is_none()
        && data.get("question").is_none()
        && data.get("Question").is_none()
        && data.get("listQuestion").is_none()
        && data.get("list_question").is_none()
        && data.get("questions").is_none()
}

fn recompute_lifecycle(g: &mut UiStateSnapshot) {
    if g.secrets_unavailable_reason.is_some() {
        g.lifecycle = AppLifecycleState::SecretsUnavailable;
        return;
    }
    let has_ready_provider = g.config.providers.iter().any(|p| {
        p.enabled
            && (p.auth_mode == genio_domain::AuthMode::None || g.secret_present.contains(&p.id))
    });
    g.lifecycle = if has_ready_provider {
        AppLifecycleState::Ready
    } else {
        AppLifecycleState::Degraded
    };
}

async fn scan_secret_presence_async(
    providers: Vec<ProviderProfile>,
    secrets: Arc<dyn SecretStore>,
) -> (HashSet<String>, Option<String>) {
    tokio::task::spawn_blocking(move || scan_secret_presence_blocking(&providers, &secrets))
        .await
        .unwrap_or_else(|e| (HashSet::new(), Some(format!("secret scan task error: {e}"))))
}

fn scan_secret_presence_blocking(
    providers: &[ProviderProfile],
    secrets: &Arc<dyn SecretStore>,
) -> (HashSet<String>, Option<String>) {
    let mut set = HashSet::new();
    let mut unavailable_reason: Option<String> = None;

    if let Err(err) = secrets.health_check()
        && err.is_unavailable()
    {
        return (set, Some(err.to_string()));
    }

    for p in providers {
        if let Some(ref sref) = p.secret_ref {
            match secrets.exists(sref) {
                Ok(true) => {
                    set.insert(p.id.clone());
                }
                Ok(false) => {}
                Err(SecretError::Unavailable(msg)) => {
                    unavailable_reason = Some(msg);
                    break;
                }
                Err(_) => {}
            }
        }
    }
    (set, unavailable_reason)
}

fn load_or_init_config(path: &Path, logs: &RedactedLogStore) -> Result<AppConfig, GenioError> {
    if !path.exists() {
        let cfg = AppConfig::default();
        save_config_atomic(path, &cfg)?;
        return Ok(cfg);
    }

    let text = std::fs::read_to_string(path).map_err(|e| GenioError::Config {
        code: "CONFIG_READ_FAILED".to_string(),
        user_message: "Không thể đọc file config.toml.".to_string(),
        technical_detail: e.to_string(),
    })?;

    match toml::from_str::<AppConfig>(&text) {
        Ok(mut cfg) => {
            if cfg.config_version < CURRENT_CONFIG_VERSION {
                let backup = path.with_extension(format!("toml.bak-v{}", cfg.config_version));
                let _ = std::fs::copy(path, backup);
                if cfg.config_version < 2 {
                    for dom in default_allowed_ioe_domains() {
                        if !cfg
                            .capture
                            .allowed_domains
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(&dom))
                        {
                            cfg.capture.allowed_domains.push(dom);
                        }
                    }
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v1->v2: added api-edu.go.vn, go.vn, vtconline.vn to allowed_domains",
                    );
                }
                if cfg.config_version < 3 {
                    if cfg.queue.max_parallel_batches <= 1 {
                        cfg.queue.max_parallel_batches = 3;
                    }
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v2->v3: enabled parallel batching and auto-listen defaults",
                    );
                }
                if cfg.config_version < 4 {
                    cfg.capture.browser_popup_enabled = true;
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v3->v4: enabled in-browser floating answer popup",
                    );
                }
                if cfg.config_version < 5 {
                    for p in &mut cfg.providers {
                        if matches!(
                            p.kind,
                            genio_domain::ProviderKind::GeminiNative
                                | genio_domain::ProviderKind::OpenAiCompatible
                        ) && p.stream_format == genio_domain::StreamFormat::None
                        {
                            p.stream_format = genio_domain::StreamFormat::Sse;
                        }
                    }
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v4->v5: enabled live SSE streaming for Gemini/OpenAI providers",
                    );
                }
                if cfg.config_version < 6 {
                    if let Some(legacy_start) = cfg.app.start_with_windows.take()
                        && legacy_start
                    {
                        cfg.app.start_on_login = true;
                    }
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v5->v6: transitioned start_with_windows -> start_on_login",
                    );
                }
                if cfg.config_version < 7 {
                    cfg.analysis.repair_malformed_output = true;
                    for p in &mut cfg.providers {
                        if p.kind == genio_domain::ProviderKind::GeminiNative
                            && p.max_output_tokens.is_some_and(|t| t < 8192)
                        {
                            p.max_output_tokens = Some(8192);
                        }
                    }
                    logs.push(
                        LogLevel::Info,
                        "Config",
                        None,
                        "Migrated config v6->v7: enabled JSON auto-repair and 8192 max_output_tokens for Gemini",
                    );
                }
                cfg.config_version = CURRENT_CONFIG_VERSION;
                save_config_atomic(path, &cfg)?;
            }
            Ok(cfg)
        }
        Err(e) => {
            logs.push(
                LogLevel::Warn,
                "Config",
                None,
                &format!("Invalid config.toml backed up: {e}"),
            );
            let backup = path.with_extension("toml.corrupt");
            let _ = std::fs::rename(path, backup);
            let cfg = AppConfig::default();
            save_config_atomic(path, &cfg)?;
            Ok(cfg)
        }
    }
}

fn save_config_atomic(path: &Path, cfg: &AppConfig) -> Result<(), GenioError> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let toml_str = toml::to_string_pretty(cfg).map_err(|e| GenioError::Config {
        code: "CONFIG_SERIALIZE_FAILED".to_string(),
        user_message: "Không thể serialize config.".to_string(),
        technical_detail: e.to_string(),
    })?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, toml_str).map_err(|e| GenioError::Config {
        code: "CONFIG_WRITE_FAILED".to_string(),
        user_message: "Không thể ghi file cấu hình.".to_string(),
        technical_detail: e.to_string(),
    })?;
    let _ = set_private_file_permissions(&tmp);
    std::fs::rename(&tmp, path).map_err(|e| GenioError::Config {
        code: "CONFIG_RENAME_FAILED".to_string(),
        user_message: "Không thể cập nhật file cấu hình.".to_string(),
        technical_detail: e.to_string(),
    })?;
    let _ = set_private_file_permissions(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use genio_domain::{AuthMode, ProviderKind, ValidationStatus};
    use genio_secrets::{InMemorySecretStore, UnavailableSecretStore};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_e2e_mock_server() -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    let _ = stream.read(&mut buf).await;
                    let ai_payload = serde_json::json!({
                        "schema_version": 1,
                        "items": [
                            { "question_id": "9001", "suggested_answer": "A", "explanation": "Teacher is speaking.", "status": "answered", "warnings": [] },
                            { "question_id": "9002", "suggested_answer": "B", "explanation": "Beta fits best.", "status": "answered", "warnings": [] },
                            { "question_id": "9003", "suggested_answer": "Sample open answer", "explanation": "Open-ended sample.", "status": "answered", "warnings": [] }
                        ]
                    });
                    let body = serde_json::json!({
                        "choices": [{ "message": { "content": ai_payload.to_string() } }]
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });
        addr
    }

    #[tokio::test]
    async fn end_to_end_import_analyze_history_and_delete_secret() {
        let addr = spawn_e2e_mock_server().await;

        let root = std::env::temp_dir().join(format!("genio_e2e_{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        let ctrl = AppController::bootstrap(paths, Some(secrets.clone()))
            .await
            .unwrap();

        let prof = ProviderProfile {
            id: "mock-oai".into(),
            name: "Mock OpenAI".into(),
            kind: ProviderKind::OpenAiCompatible,
            enabled: true,
            is_default: true,
            base_url: format!("http://{addr}/v1"),
            path: "/chat/completions".into(),
            model: "test-model".into(),
            auth_mode: AuthMode::Bearer,
            allow_insecure_http: true,
            ..Default::default()
        };
        ctrl.save_provider_profile(prof, Some("e2e-secret-key-999".into()), false)
            .await
            .unwrap();
        assert!(secrets.exists("genio/provider/mock-oai").unwrap());

        let test_res = ctrl.test_provider_connection("mock-oai").await;
        assert!(test_res.ok);

        let fixture = include_bytes!("../../../tests/fixtures/sanitized/valid_variable_exam.json");
        let preview = ctrl.preview_import_json(CaptureSource::JsonImport, fixture);
        assert!(preview.error_message.is_none());
        assert!(
            !preview
                .redacted_json_pretty
                .contains("REDACTED_FAKE_TOKEN_SHOULD_BE_STRIPPED")
        );
        let report = preview.report.unwrap();
        let exam = report.snapshot.clone();
        ctrl.confirm_import_report(report).await.unwrap();

        let job_id = ctrl
            .start_analysis(exam, "mock-oai", AnalysisMode::Explain)
            .await
            .unwrap();

        let mut completed_res = None;
        for _ in 0..80 {
            if ctrl.snapshot().active_jobs.is_empty()
                && let Ok(Some(res)) = ctrl.storage.load_result(job_id).await
                && !res.items.is_empty()
            {
                completed_res = Some(res);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let res = completed_res.expect("E2E analysis job should complete with result items");
        assert!(!res.needs_review);
        assert_eq!(res.items.len(), 3);
        assert!(
            res.items
                .iter()
                .all(|i| i.validation_status == ValidationStatus::Valid)
        );

        let hist = ctrl
            .storage
            .query_history(HistoryQuery::default())
            .await
            .unwrap();
        assert_eq!(hist.len(), 1);
        ctrl.mark_item_reviewed(job_id, "9001", true).await.unwrap();

        let cfg_text = std::fs::read_to_string(&ctrl.paths.config_file).unwrap();
        assert!(!cfg_text.contains("e2e-secret-key-999"));

        ctrl.delete_provider_profile("mock-oai").await.unwrap();
        assert!(!secrets.exists("genio/provider/mock-oai").unwrap());

        ctrl.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn fifty_job_stability_and_security_canary_scan() {
        let addr = spawn_e2e_mock_server().await;
        let root = std::env::temp_dir().join(format!("genio_50jobs_{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        let ctrl = AppController::bootstrap(paths, Some(secrets.clone()))
            .await
            .unwrap();

        let canary = "GENIO_CANARY_SECRET_XYZ_987654";
        let prof = ProviderProfile {
            id: "mock-50".into(),
            name: "Mock 50".into(),
            kind: ProviderKind::OpenAiCompatible,
            enabled: true,
            is_default: true,
            base_url: format!("http://{addr}/v1"),
            path: "/chat/completions".into(),
            model: "test-model".into(),
            auth_mode: AuthMode::Bearer,
            allow_insecure_http: true,
            ..Default::default()
        };
        ctrl.save_provider_profile(prof.clone(), Some(canary.into()), false)
            .await
            .unwrap();

        ctrl.duplicate_provider_profile("mock-50", false)
            .await
            .unwrap();
        let copy_id = ctrl
            .snapshot()
            .config
            .providers
            .iter()
            .find(|p| p.id != "mock-50")
            .unwrap()
            .id
            .clone();
        assert!(
            !secrets
                .exists(&format!("genio/provider/{copy_id}"))
                .unwrap()
        );

        let fixture = include_bytes!("../../../tests/fixtures/sanitized/valid_variable_exam.json");
        let report = ctrl
            .preview_import_json(CaptureSource::JsonImport, fixture)
            .report
            .unwrap();
        let exam = report.snapshot.clone();
        ctrl.confirm_import_report(report).await.unwrap();

        let mut job_ids = Vec::with_capacity(50);
        for _ in 0..50 {
            let jid = ctrl
                .start_analysis(exam.clone(), "mock-50", AnalysisMode::Explain)
                .await
                .unwrap();
            job_ids.push(jid);
            for _ in 0..80 {
                if ctrl.snapshot().active_jobs.is_empty() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
        assert!(ctrl.snapshot().active_jobs.is_empty());

        let last_id = *job_ids.last().unwrap();
        let last_res = ctrl.storage.load_result(last_id).await.unwrap().unwrap();
        assert_eq!(last_res.items.len(), 3);

        let cfg_bytes = std::fs::read(&ctrl.paths.config_file).unwrap();
        assert!(!String::from_utf8_lossy(&cfg_bytes).contains(canary));

        let db_bytes = std::fs::read(&ctrl.paths.db_file).unwrap();
        assert!(!String::from_utf8_lossy(&db_bytes).contains(canary));

        let exported_prof = serde_json::to_string(&prof.to_export()).unwrap();
        assert!(!exported_prof.contains(canary));
        assert!(exported_prof.contains("\"requires_secret\":true"));

        let portable_cfg = ctrl.export_portable_config_json().unwrap();
        assert!(!portable_cfg.contains(canary));
        assert!(!portable_cfg.contains("genio/provider/mock-50"));

        let exported_res_json = serde_json::to_string(&last_res).unwrap();
        assert!(!exported_res_json.contains(canary));

        let diag_bundle = ctrl.logs.export_redacted_bundle("diag");
        assert!(!diag_bundle.contains(canary));

        assert_eq!(ctrl.check_db_integrity().await.unwrap(), "ok");

        ctrl.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn migrates_v1_and_v5_configs_including_start_with_windows() {
        let root = std::env::temp_dir().join(format!("genio_mig_{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        paths.ensure_dirs().unwrap();
        let v1_toml = r#"
config_version = 1

[app]
start_with_windows = true

[capture]
browser = "auto"
allowed_domains = ["ioe.vn"]
target_url = "https://ioe.vn/trang-chu"
"#;
        std::fs::write(&paths.config_file, v1_toml).unwrap();

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        let ctrl = AppController::bootstrap(paths, Some(secrets))
            .await
            .unwrap();
        let snap = ctrl.snapshot();
        assert_eq!(snap.config.config_version, CURRENT_CONFIG_VERSION);
        assert!(snap.config.app.start_on_login);
        assert!(snap.config.capture.auto_listen_on_startup);
        assert!(snap.config.capture.auto_analyze_on_capture);
        assert!(snap.config.capture.auto_show_results_on_capture);
        assert_eq!(snap.config.queue.max_parallel_batches, 3);
        assert!(
            snap.config
                .capture
                .allowed_domains
                .iter()
                .any(|d| d == "api-edu.go.vn")
        );
        assert!(
            snap.config
                .capture
                .allowed_domains
                .iter()
                .any(|d| d == "go.vn")
        );

        let saved_toml = std::fs::read_to_string(&ctrl.paths.config_file).unwrap();
        assert!(saved_toml.contains("start_on_login = true"));
        assert!(!saved_toml.contains("start_with_windows"));

        assert!(is_non_exam_json(
            br#"{"code":0,"message":"ok","data":{"AccountId":1}}"#
        ));
        assert!(!is_non_exam_json(
            br#"{"code":0,"data":{"game":{"question":[{"id":1}]}}}"#
        ));

        ctrl.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn unavailable_secret_store_sets_secrets_unavailable_lifecycle_and_prevents_plaintext() {
        let root = std::env::temp_dir().join(format!("genio_unavail_{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        let secrets: Arc<dyn SecretStore> =
            Arc::new(UnavailableSecretStore::new("GNOME Keyring locked"));
        let ctrl = AppController::bootstrap_with_options(
            paths,
            BootstrapOptions {
                secrets: Some(secrets),
                disable_browser_discovery: true,
            },
        )
        .await
        .unwrap();

        let snap = ctrl.snapshot();
        assert_eq!(snap.lifecycle, AppLifecycleState::SecretsUnavailable);
        assert!(
            snap.secrets_unavailable_reason
                .as_deref()
                .unwrap_or("")
                .contains("GNOME Keyring locked")
        );

        let err = ctrl
            .save_provider_profile(
                ProviderProfile::default(),
                Some("SHOULD_NEVER_HIT_DISK_123".into()),
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(err.details().code, "SECRETS_UNAVAILABLE");

        let cfg_text = std::fs::read_to_string(&ctrl.paths.config_file).unwrap();
        assert!(!cfg_text.contains("SHOULD_NEVER_HIT_DISK_123"));

        ctrl.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn portable_config_export_and_import_preview_roundtrip() {
        let root = std::env::temp_dir().join(format!("genio_portable_{}", Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        let ctrl = AppController::bootstrap_with_options(
            paths,
            BootstrapOptions {
                secrets: Some(secrets),
                disable_browser_discovery: true,
            },
        )
        .await
        .unwrap();

        let prof = ProviderProfile {
            id: "gem-1".into(),
            name: "My Gemini".into(),
            ..Default::default()
        };
        ctrl.save_provider_profile(prof, Some("SECRET_NEVER_EXPORTED".into()), false)
            .await
            .unwrap();

        let exported = ctrl.export_portable_config_json().unwrap();
        assert!(!exported.contains("SECRET_NEVER_EXPORTED"));

        let preview = ctrl.preview_portable_config_import(&exported).unwrap();
        assert_eq!(preview.provider_count, 1);
        assert_eq!(preview.stripped_secrets_count, 1);

        ctrl.apply_portable_config_import(preview).await.unwrap();
        assert_eq!(ctrl.snapshot().config.providers.len(), 1);

        ctrl.shutdown().await;
        let _ = std::fs::remove_dir_all(&root);
    }
}
