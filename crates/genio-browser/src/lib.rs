mod bidi;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use genio_domain::{CaptureSource, CaptureState, CapturedPayload, GenioError};
use genio_platform::{
    configure_isolated_process_group, set_private_dir_permissions, terminate_child_tree,
};
use genio_telemetry::{LogLevel, RedactedLogStore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

pub use genio_platform::{
    BrowserCandidate, BrowserKind, BrowserProtocol, discover_installed_browsers,
    validate_custom_browser_executable,
};

pub(crate) const POPUP_SCRIPT: &str = include_str!("popup.js");
pub(crate) const POPUP_DESTROY_EXPR: &str = "if (window.__genioPopup && typeof window.__genioPopup.destroy === 'function') { window.__genioPopup.destroy(); }";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserPopupPair {
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct BrowserPopupItem {
    #[serde(default)]
    pub question_id: String,
    pub index: usize,
    pub prompt: String,
    pub answer: String,
    pub note: String,
    #[serde(default)]
    pub warning: String,
    pub valid: bool,
    #[serde(default)]
    pub kind_label: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub pairs: Vec<BrowserPopupPair>,
    #[serde(default)]
    pub audio_url: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BrowserPopupState {
    pub exam_key: String,
    pub status: String,
    pub title: String,
    pub subtitle: String,
    #[serde(default)]
    pub shared_passage: String,
    #[serde(default)]
    pub progress_pct: u8,
    pub items: Vec<BrowserPopupItem>,
}

impl Default for BrowserPopupState {
    fn default() -> Self {
        Self {
            exam_key: String::new(),
            status: "listening".to_string(),
            title: "Minato IOE".to_string(),
            subtitle: "Đang tự lắng nghe IOE — vào bài thi để tự giải".to_string(),
            shared_passage: String::new(),
            progress_pct: 0,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    pub browser_preference: String,
    pub custom_browser_path: Option<PathBuf>,
    pub profile_dir: PathBuf,
    pub target_url: String,
    pub allowed_domains: Vec<String>,
    pub max_payload_bytes: usize,
    pub popup_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct CaptureSession {
    pub id: Uuid,
    pub cdp_port: u16,
    pub browser_name: String,
}

#[async_trait]
pub trait BrowserCapture: Send + Sync {
    async fn discover(&self) -> Result<Vec<BrowserCandidate>, GenioError>;
    async fn start(
        &self,
        config: CaptureConfig,
        state_tx: mpsc::Sender<CaptureState>,
        payload_tx: mpsc::Sender<CapturedPayload>,
    ) -> Result<CaptureSession, GenioError>;
    async fn stop(&self, session_id: Uuid) -> Result<(), GenioError>;
}

struct ActiveSession {
    cancel: CancellationToken,
    child: Arc<Mutex<Option<Child>>>,
}

pub struct ChromiumCdpBrowserAdapter {
    logs: RedactedLogStore,
    sessions: Arc<Mutex<HashMap<Uuid, ActiveSession>>>,
    popup_tx: watch::Sender<Option<BrowserPopupState>>,
}

/// Backward-compatible alias for callers referencing the legacy Windows adapter name.
pub type WindowsCdpBrowserAdapter = ChromiumCdpBrowserAdapter;

impl ChromiumCdpBrowserAdapter {
    pub fn new(logs: RedactedLogStore) -> Self {
        let (popup_tx, _) = watch::channel(None);
        Self {
            logs,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            popup_tx,
        }
    }

    pub fn set_popup_state(&self, state: Option<BrowserPopupState>) {
        let _ = self.popup_tx.send(state);
    }

    pub async fn stop_all(&self) {
        let ids: Vec<Uuid> = {
            let guard = self.sessions.lock().await;
            guard.keys().copied().collect()
        };
        for id in ids {
            let _ = self.stop(id).await;
        }
    }

    async fn start_firefox_bidi(
        &self,
        candidate: BrowserCandidate,
        config: CaptureConfig,
        state_tx: mpsc::Sender<CaptureState>,
        payload_tx: mpsc::Sender<CapturedPayload>,
    ) -> Result<CaptureSession, GenioError> {
        let ff_profile = bidi::firefox_profile_dir(&config.profile_dir);
        let session_id = Uuid::new_v4();
        let cancel = CancellationToken::new();

        let (endpoint, child_opt) = if let Some(existing) =
            bidi::probe_existing_bidi_endpoint(&ff_profile).await
        {
            self.logs.push(
                LogLevel::Info,
                "Browser",
                None,
                &format!(
                    "Re-attaching to active Minato IOE Firefox BiDi loopback port {}",
                    existing.port
                ),
            );
            (existing, None)
        } else {
            let _ = state_tx.send(CaptureState::LaunchingBrowser).await;
            let (ep, child) = bidi::launch_firefox_bidi(&candidate, &ff_profile, &cancel).await?;
            (ep, Some(child))
        };

        let bidi_port = endpoint.port;
        let child_arc = Arc::new(Mutex::new(child_opt));
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(
                session_id,
                ActiveSession {
                    cancel: cancel.clone(),
                    child: child_arc.clone(),
                },
            );
        }

        let logs = self.logs.clone();
        let sessions = self.sessions.clone();
        let popup_rx = self.popup_tx.subscribe();
        tokio::spawn(async move {
            let _ = state_tx.send(CaptureState::WaitingForUser).await;
            let res = bidi::run_bidi_loop(
                endpoint,
                config,
                state_tx.clone(),
                payload_tx,
                popup_rx,
                cancel.clone(),
                logs.clone(),
            )
            .await;

            if let Err(e) = res {
                let d = e.details();
                logs.push(LogLevel::Warn, "Browser", None, &d.technical_detail);
                let _ = state_tx.send(CaptureState::Failed(d.user_message)).await;
            } else {
                let _ = state_tx.send(CaptureState::Stopped).await;
            }

            if let Some(mut child) = child_arc.lock().await.take() {
                terminate_child_tree(&mut child, Duration::from_secs(3)).await;
            }
            sessions.lock().await.remove(&session_id);
        });

        Ok(CaptureSession {
            id: session_id,
            cdp_port: bidi_port,
            browser_name: candidate.display_name,
        })
    }

    /// Launches the selected browser on Minato IOE's dedicated profile in normal mode
    /// (without remote debugging flags) so one-time Google/GoID sign-in completes cleanly
    /// and remains saved for future capture sessions.
    pub async fn open_login_window(&self, config: CaptureConfig) -> Result<String, GenioError> {
        self.stop_all().await;
        let candidates = discover_installed_browsers();
        let candidate = select_candidate(
            &candidates,
            &config.browser_preference,
            config.custom_browser_path.as_deref(),
        )
        .ok_or_else(|| GenioError::Capture {
            code: "NO_BROWSER_FOUND".to_string(),
            user_message: "Không tìm thấy trình duyệt được hỗ trợ để mở trang đăng nhập IOE."
                .to_string(),
            technical_detail: "no supported browser found for login window".to_string(),
        })?;

        let mut cmd = Command::new(&candidate.executable_path);
        match candidate.protocol {
            BrowserProtocol::FirefoxBiDi => {
                let ff_profile = bidi::firefox_profile_dir(&config.profile_dir);
                std::fs::create_dir_all(&ff_profile).map_err(|e| GenioError::Capture {
                    code: "PROFILE_DIR_FAILED".to_string(),
                    user_message: "Không thể tạo thư mục profile riêng cho Firefox.".to_string(),
                    technical_detail: e.to_string(),
                })?;
                let _ = set_private_dir_permissions(&ff_profile);
                cmd.arg("--no-remote")
                    .arg("--profile")
                    .arg(&ff_profile)
                    .arg(&config.target_url);
            }
            BrowserProtocol::ChromiumCdp => {
                std::fs::create_dir_all(&config.profile_dir).map_err(|e| GenioError::Capture {
                    code: "PROFILE_DIR_FAILED".to_string(),
                    user_message: "Không thể tạo thư mục profile riêng cho trình duyệt."
                        .to_string(),
                    technical_detail: e.to_string(),
                })?;
                let _ = set_private_dir_permissions(&config.profile_dir);
                cmd.arg(format!("--user-data-dir={}", config.profile_dir.display()))
                    .arg("--no-first-run")
                    .arg("--no-default-browser-check")
                    .arg(&config.target_url);
            }
        }

        cmd.spawn().map_err(|e| GenioError::Capture {
            code: "BROWSER_SPAWN_FAILED".to_string(),
            user_message: format!("Không thể mở {} để đăng nhập.", candidate.display_name),
            technical_detail: e.to_string(),
        })?;

        Ok(candidate.display_name)
    }
}

/// Strips query parameters and fragments from URLs before logging or storing metadata
/// so ephemeral tokens in IOE URLs (`?token=...`) are never persisted.
pub fn sanitize_url_for_log(url_str: &str) -> String {
    match Url::parse(url_str) {
        Ok(mut u) => {
            u.set_query(None);
            u.set_fragment(None);
            u.to_string()
        }
        Err(_) => "[INVALID_URL]".to_string(),
    }
}

pub fn is_loopback_ws_url(ws_url: &str) -> bool {
    let Ok(parsed) = Url::parse(ws_url) else {
        return false;
    };
    if !matches!(parsed.scheme(), "ws" | "wss") {
        return false;
    }
    matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
}

pub fn is_target_response_url(url_str: &str, allowed_domains: &[String]) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    let domain_ok = allowed_domains.is_empty()
        || allowed_domains.iter().any(|d| {
            let d = d.trim().to_ascii_lowercase();
            !d.is_empty() && (host_lower == d || host_lower.ends_with(&format!(".{d}")))
        });
    if !domain_ok {
        return false;
    }
    let path_lower = parsed.path().to_ascii_lowercase();
    if path_lower.contains("answercheck")
        || path_lower.contains("checkanswer")
        || path_lower.contains("sendanswer")
        || path_lower.contains("finishgame")
        || path_lower.contains("endgame")
        || path_lower.contains("saveresult")
        || path_lower.contains("submit")
        || path_lower.contains("heartbeat")
        || path_lower.contains("analytics")
        || path_lower.contains("tracking")
        || path_lower.contains("/user-service/")
        || path_lower.contains("setinfo")
        || path_lower.contains("login")
        || path_lower.contains("logout")
        || path_lower.contains("authen")
        || path_lower.contains("refreshtoken")
        || path_lower.contains("ranking")
        || path_lower.contains("leaderboard")
        || path_lower.contains("checkin")
        || path_lower.contains("notification")
    {
        return false;
    }
    if [
        ".js", ".css", ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".ico", ".mp3", ".wav",
        ".ogg", ".m4a", ".mp4", ".webm", ".woff", ".woff2", ".ttf", ".wasm", ".map",
    ]
    .iter()
    .any(|ext| path_lower.ends_with(ext))
    {
        return false;
    }
    if path_lower.contains("getinfo")
        || path_lower.contains("getexamthithuinfo")
        || path_lower.contains("getthithuinfo")
        || path_lower.contains("getexam")
        || path_lower.contains("getquestion")
        || path_lower.contains("getlistquestion")
        || path_lower.contains("startgame")
        || path_lower.contains("startexam")
        || path_lower.contains("getexercise")
        || path_lower.contains("getgamedata")
        || path_lower.contains("examinfo")
        || path_lower.contains("gameinfo")
        || path_lower.contains("examdetail")
        || path_lower.contains("gamedetail")
        || path_lower.contains("getround")
        || path_lower.contains("gettest")
        || path_lower.contains("getbaithi")
        || path_lower.contains("loadexam")
        || path_lower.contains("loadgame")
        || path_lower.contains("getpractice")
        || path_lower.contains("getmock")
        || path_lower.contains("examdata")
        || path_lower.contains("getgame")
        || path_lower.contains("playgame")
        || path_lower.contains("playexam")
    {
        return true;
    }
    // Future-proof fallback: capture any non-excluded API response under IOE backend routes
    // (non-exam JSON responses are silently ignored by the application parser).
    (path_lower.contains("/ioe-service/")
        || path_lower.contains("/gameapi/")
        || path_lower.contains("/demogame/")
        || path_lower.contains("/thithu/"))
        && !path_lower.ends_with("config.json")
        && !path_lower.contains("gameconfig")
}

fn should_capture_response(params: &Value, allowed_domains: &[String]) -> Option<(String, String)> {
    let req_id = params.get("requestId").and_then(Value::as_str)?.to_string();
    let res_type = params.get("type").and_then(Value::as_str).unwrap_or("");
    if res_type.eq_ignore_ascii_case("Preflight")
        || res_type.eq_ignore_ascii_case("Image")
        || res_type.eq_ignore_ascii_case("Media")
        || res_type.eq_ignore_ascii_case("Font")
        || res_type.eq_ignore_ascii_case("Stylesheet")
        || res_type.eq_ignore_ascii_case("Script")
    {
        return None;
    }

    let response = params.get("response")?;
    let url_str = response.get("url").and_then(Value::as_str)?;
    if !is_target_response_url(url_str, allowed_domains) {
        return None;
    }

    let status = response.get("status").and_then(Value::as_i64).unwrap_or(0);
    if !(200..300).contains(&status) || status == 204 {
        return None;
    }

    let mut mime = response
        .get("mimeType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if mime.is_empty()
        && let Some(headers) = response.get("headers").and_then(Value::as_object)
    {
        for (k, v) in headers {
            if k.eq_ignore_ascii_case("content-type")
                && let Some(ct) = v.as_str()
            {
                mime = ct.to_ascii_lowercase();
                break;
            }
        }
    }
    if !mime.is_empty()
        && !mime.contains("json")
        && !mime.contains("text")
        && !mime.contains("javascript")
        && !mime.contains("octet-stream")
    {
        return None;
    }

    Some((req_id, sanitize_url_for_log(url_str)))
}

fn should_attach_target(target_info: &Value) -> bool {
    let ttype = target_info
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !matches!(ttype, "page" | "iframe" | "worker" | "service_worker") {
        return false;
    }
    let url = target_info
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    !url.starts_with("chrome-extension://")
        && !url.starts_with("extension://")
        && !url.starts_with("devtools://")
        && !url.starts_with("edge://")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DevToolsPortFile {
    pub port: u16,
    pub ws_path: Option<String>,
}

pub(crate) fn parse_devtools_active_port_content(content: &str) -> Option<DevToolsPortFile> {
    let mut lines = content.lines().map(str::trim).filter(|l| !l.is_empty());
    let port = lines.next()?.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    let ws_path = lines
        .next()
        .filter(|p| p.starts_with('/'))
        .map(ToString::to_string);
    Some(DevToolsPortFile { port, ws_path })
}

fn read_devtools_active_port_file(profile_dir: &Path) -> Option<DevToolsPortFile> {
    let path = profile_dir.join("DevToolsActivePort");
    let content = std::fs::read_to_string(path).ok()?;
    parse_devtools_active_port_content(&content)
}

async fn resolve_browser_ws(
    client: &reqwest::Client,
    port: u16,
    fallback_ws_path: Option<&str>,
) -> Option<(String, bool)> {
    let version_url = format!("http://127.0.0.1:{port}/json/version");
    if let Ok(resp) = client.get(&version_url).send().await
        && resp.status().is_success()
        && let Ok(ver) = resp.json::<Value>().await
        && let Some(u) = ver.get("webSocketDebuggerUrl").and_then(Value::as_str)
        && is_loopback_ws_url(u)
    {
        return Some((u.to_string(), true));
    }

    let list_url = format!("http://127.0.0.1:{port}/json/list");
    if let Ok(resp) = client.get(&list_url).send().await
        && resp.status().is_success()
        && let Ok(tabs) = resp.json::<Vec<Value>>().await
    {
        for tab in tabs {
            if tab.get("type").and_then(Value::as_str) == Some("page")
                && let Some(u) = tab.get("webSocketDebuggerUrl").and_then(Value::as_str)
                && is_loopback_ws_url(u)
            {
                return Some((u.to_string(), false));
            }
        }
    }

    if let Some(ws_path) = fallback_ws_path {
        let candidate = format!("ws://127.0.0.1:{port}{ws_path}");
        if is_loopback_ws_url(&candidate) {
            return Some((candidate, true));
        }
    }
    None
}

async fn wait_for_devtools_active_port(
    profile_dir: &Path,
    child: &mut Child,
    cancel: &CancellationToken,
) -> Result<DevToolsPortFile, GenioError> {
    for _ in 0..100 {
        if cancel.is_cancelled() {
            return Err(GenioError::Capture {
                code: "CDP_CANCELLED".to_string(),
                user_message: "Đã hủy kết nối trình duyệt.".to_string(),
                technical_detail: "cancelled while waiting for DevToolsActivePort".to_string(),
            });
        }
        if let Some(parsed) = read_devtools_active_port_file(profile_dir) {
            return Ok(parsed);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(GenioError::Capture {
                code: "BROWSER_EXITED_EARLY".to_string(),
                user_message:
                    "Trình duyệt đóng trước khi mở cổng CDP. Hãy thử khởi động lại capture."
                        .to_string(),
                technical_detail: format!("browser exited early with status {status}"),
            });
        }
        tokio::select! {
            _ = cancel.cancelled() => {
                return Err(GenioError::Capture {
                    code: "CDP_CANCELLED".to_string(),
                    user_message: "Đã hủy kết nối trình duyệt.".to_string(),
                    technical_detail: "cancelled while waiting for DevToolsActivePort".to_string(),
                });
            }
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }

    Err(GenioError::Capture {
        code: "CDP_PORT_TIMEOUT".to_string(),
        user_message:
            "Trình duyệt không phản hồi cổng CDP trong thời gian chờ. Bạn vẫn có thể dùng Import JSON."
                .to_string(),
        technical_detail: "timed out waiting for DevToolsActivePort in dedicated profile"
            .to_string(),
    })
}

#[async_trait]
impl BrowserCapture for ChromiumCdpBrowserAdapter {
    async fn discover(&self) -> Result<Vec<BrowserCandidate>, GenioError> {
        Ok(discover_installed_browsers())
    }

    async fn start(
        &self,
        config: CaptureConfig,
        state_tx: mpsc::Sender<CaptureState>,
        payload_tx: mpsc::Sender<CapturedPayload>,
    ) -> Result<CaptureSession, GenioError> {
        let _ = state_tx.send(CaptureState::DiscoveringBrowser).await;
        let candidates = self.discover().await?;
        let candidate = select_candidate(
            &candidates,
            &config.browser_preference,
            config.custom_browser_path.as_deref(),
        )
        .ok_or_else(|| GenioError::Capture {
            code: "NO_BROWSER_FOUND".to_string(),
            user_message:
                "Không tìm thấy trình duyệt được hỗ trợ (Firefox/LibreWolf/Floorp/Zen hoặc Chrome/Chromium/Edge/Brave/Vivaldi/Opera). Bạn có thể chọn đường dẫn trình duyệt hoặc dùng Import JSON."
                    .to_string(),
            technical_detail: "no supported Chromium or Firefox-family executable detected"
                .to_string(),
        })?;

        if candidate.protocol == BrowserProtocol::FirefoxBiDi {
            return self
                .start_firefox_bidi(candidate, config, state_tx, payload_tx)
                .await;
        }

        std::fs::create_dir_all(&config.profile_dir).map_err(|e| GenioError::Capture {
            code: "PROFILE_DIR_FAILED".to_string(),
            user_message: "Không thể tạo thư mục profile riêng cho browser Minato IOE.".to_string(),
            technical_detail: e.to_string(),
        })?;
        let _ = set_private_dir_permissions(&config.profile_dir);

        let probe_client = reqwest::Client::builder()
            .timeout(Duration::from_millis(800))
            .build()
            .ok();

        // Re-attach if an earlier GENIO-owned browser is still alive on this dedicated profile.
        let mut reused_port: Option<DevToolsPortFile> = None;
        if let Some(existing) = read_devtools_active_port_file(&config.profile_dir)
            && let Some(ref client) = probe_client
            && resolve_browser_ws(client, existing.port, existing.ws_path.as_deref())
                .await
                .is_some()
        {
            self.logs.push(
                LogLevel::Info,
                "Browser",
                None,
                &format!(
                    "Re-attaching to active GENIO browser loopback CDP port {}",
                    existing.port
                ),
            );
            reused_port = Some(existing);
        }

        let session_id = Uuid::new_v4();
        let cancel = CancellationToken::new();

        let (port_file, child_opt, open_target_if_reused) = if let Some(existing) = reused_port {
            (existing, None, true)
        } else {
            let stale_port_file = config.profile_dir.join("DevToolsActivePort");
            let _ = std::fs::remove_file(&stale_port_file);

            let _ = state_tx.send(CaptureState::LaunchingBrowser).await;
            let mut cmd = Command::new(&candidate.executable_path);
            // Use ephemeral loopback debugging port (0) to eliminate the bind-drop TOCTOU race.
            // Never pass `--no-sandbox` and never touch the user's normal browser profile.
            cmd.arg("--remote-debugging-port=0")
                .arg("--remote-debugging-address=127.0.0.1")
                .arg(format!("--user-data-dir={}", config.profile_dir.display()))
                .arg("--no-first-run")
                .arg("--no-default-browser-check")
                .arg(&config.target_url);
            configure_isolated_process_group(&mut cmd);

            let mut child = cmd.spawn().map_err(|e| GenioError::Capture {
                code: "BROWSER_SPAWN_FAILED".to_string(),
                user_message: format!("Không thể khởi chạy {}.", candidate.display_name),
                technical_detail: e.to_string(),
            })?;

            match wait_for_devtools_active_port(&config.profile_dir, &mut child, &cancel).await {
                Ok(pf) => (pf, Some(child), false),
                Err(err) => {
                    terminate_child_tree(&mut child, Duration::from_secs(2)).await;
                    return Err(err);
                }
            }
        };

        let cdp_port = port_file.port;
        let child_arc = Arc::new(Mutex::new(child_opt));
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(
                session_id,
                ActiveSession {
                    cancel: cancel.clone(),
                    child: child_arc.clone(),
                },
            );
        }

        let logs = self.logs.clone();
        let sessions = self.sessions.clone();
        let popup_rx = self.popup_tx.subscribe();
        tokio::spawn(async move {
            let _ = state_tx.send(CaptureState::WaitingForUser).await;
            let res = run_cdp_loop(
                port_file,
                open_target_if_reused,
                config,
                state_tx.clone(),
                payload_tx,
                popup_rx,
                cancel.clone(),
                logs.clone(),
            )
            .await;

            if let Err(e) = res {
                let d = e.details();
                logs.push(LogLevel::Warn, "Browser", None, &d.technical_detail);
                let _ = state_tx.send(CaptureState::Failed(d.user_message)).await;
            } else {
                let _ = state_tx.send(CaptureState::Stopped).await;
            }

            if let Some(mut child) = child_arc.lock().await.take() {
                terminate_child_tree(&mut child, Duration::from_secs(3)).await;
            }
            sessions.lock().await.remove(&session_id);
        });

        Ok(CaptureSession {
            id: session_id,
            cdp_port,
            browser_name: candidate.display_name,
        })
    }

    async fn stop(&self, session_id: Uuid) -> Result<(), GenioError> {
        let active = self.sessions.lock().await.remove(&session_id);
        if let Some(session) = active {
            session.cancel.cancel();
            if let Some(mut child) = session.child.lock().await.take() {
                terminate_child_tree(&mut child, Duration::from_secs(3)).await;
            }
        }
        Ok(())
    }
}

fn select_candidate(
    candidates: &[BrowserCandidate],
    pref: &str,
    custom_path: Option<&Path>,
) -> Option<BrowserCandidate> {
    if let Some(custom) = custom_path
        && !custom.as_os_str().is_empty()
        && let Some(valid) = validate_custom_browser_executable(custom)
    {
        return Some(valid);
    }

    let pref_lower = pref.trim().to_ascii_lowercase();
    let preferred_kind = match pref_lower.as_str() {
        "chrome" => Some(BrowserKind::Chrome),
        "chromium" => Some(BrowserKind::Chromium),
        "edge" => Some(BrowserKind::Edge),
        "brave" => Some(BrowserKind::Brave),
        "vivaldi" => Some(BrowserKind::Vivaldi),
        "opera" => Some(BrowserKind::Opera),
        "firefox" => Some(BrowserKind::Firefox),
        "librewolf" => Some(BrowserKind::LibreWolf),
        "floorp" => Some(BrowserKind::Floorp),
        "zen" => Some(BrowserKind::Zen),
        "waterfox" => Some(BrowserKind::Waterfox),
        _ => None,
    };

    if let Some(kind) = preferred_kind {
        candidates
            .iter()
            .find(|c| c.kind == kind)
            .cloned()
            .or_else(|| candidates.first().cloned())
    } else {
        candidates.first().cloned()
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_cdp_loop(
    port_file: DevToolsPortFile,
    open_target_if_reused: bool,
    config: CaptureConfig,
    state_tx: mpsc::Sender<CaptureState>,
    payload_tx: mpsc::Sender<CapturedPayload>,
    popup_rx: watch::Receiver<Option<BrowserPopupState>>,
    cancel: CancellationToken,
    logs: RedactedLogStore,
) -> Result<(), GenioError> {
    let port = port_file.port;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| GenioError::Capture {
            code: "CDP_HTTP_ERR".to_string(),
            user_message: "Lỗi khởi tạo client kết nối CDP.".to_string(),
            technical_detail: e.to_string(),
        })?;

    let mut ws_info: Option<(String, bool)> = None;
    for _ in 0..35 {
        if cancel.is_cancelled() {
            return Ok(());
        }
        if let Some(found) = resolve_browser_ws(&client, port, port_file.ws_path.as_deref()).await {
            ws_info = Some(found);
            break;
        }
        tokio::select! {
            _ = cancel.cancelled() => return Ok(()),
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
    }

    let (ws_url, is_browser_ws) = ws_info.ok_or_else(|| GenioError::Capture {
        code: "CDP_CONNECT_TIMEOUT".to_string(),
        user_message:
            "Không kết nối được phiên CDP của browser. Hãy thử lại hoặc dùng Import JSON."
                .to_string(),
        technical_detail: format!("CDP endpoint did not expose WS on 127.0.0.1:{port}"),
    })?;

    if !is_loopback_ws_url(&ws_url) {
        return Err(GenioError::Capture {
            code: "CDP_NON_LOOPBACK_REJECTED".to_string(),
            user_message: "Đã chặn kết nối CDP ngoài loopback vì lý do bảo mật.".to_string(),
            technical_detail: format!(
                "refused non-loopback ws url: {}",
                sanitize_url_for_log(&ws_url)
            ),
        });
    }

    let (ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .map_err(|e| GenioError::Capture {
            code: "CDP_WS_FAILED".to_string(),
            user_message: "Kết nối WebSocket CDP thất bại.".to_string(),
            technical_detail: e.to_string(),
        })?;

    drive_cdp_ws(
        ws,
        is_browser_ws,
        open_target_if_reused,
        port,
        config,
        state_tx,
        payload_tx,
        popup_rx,
        cancel,
        logs,
    )
    .await
}

pub fn is_allowed_page_url(url_str: &str, allowed_domains: &[String]) -> bool {
    let Ok(u) = Url::parse(url_str) else {
        return false;
    };
    if !matches!(u.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = u.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    if allowed_domains.is_empty() {
        return h == "ioe.vn" || h.ends_with(".ioe.vn");
    }
    allowed_domains.iter().any(|d| {
        let d = d.trim().to_ascii_lowercase();
        !d.is_empty() && (h == d || h.ends_with(&format!(".{d}")))
    })
}

pub(crate) fn build_popup_eval_expr(state: Option<&BrowserPopupState>) -> String {
    match state {
        Some(st) => {
            let state_json = serde_json::to_string(st).unwrap_or_else(|_| "null".to_string());
            format!(
                "window.__genioPendingState = {state_json};\n{POPUP_SCRIPT}\nif (window.__genioPopup) window.__genioPopup.setState({state_json});"
            )
        }
        None => POPUP_DESTROY_EXPR.to_string(),
    }
}

async fn send_cdp_cmd<S>(
    ws: &mut S,
    next_cmd_id: &mut u64,
    session_id: Option<&str>,
    method: &str,
    params: Value,
) where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    *next_cmd_id += 1;
    let mut cmd = json!({
        "id": *next_cmd_id,
        "method": method,
        "params": params
    });
    if let Some(sid) = session_id
        && !sid.is_empty()
    {
        cmd["sessionId"] = Value::String(sid.to_string());
    }
    let _ = ws.send(Message::Text(cmd.to_string().into())).await;
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn drive_cdp_ws<S>(
    mut ws: S,
    is_browser_ws: bool,
    open_target_if_reused: bool,
    port: u16,
    config: CaptureConfig,
    state_tx: mpsc::Sender<CaptureState>,
    payload_tx: mpsc::Sender<CapturedPayload>,
    mut popup_rx: watch::Receiver<Option<BrowserPopupState>>,
    cancel: CancellationToken,
    logs: RedactedLogStore,
) -> Result<(), GenioError>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
        + Unpin,
{
    let mut next_cmd_id = 10u64;
    let mut get_targets_cmd_id: Option<u64> = None;
    let mut page_sessions: HashMap<String, String> = HashMap::new();

    if is_browser_ws {
        for (method, params) in [
            (
                "Target.setAutoAttach",
                json!({
                    "autoAttach": true,
                    "waitForDebuggerOnStart": false,
                    "flatten": true
                }),
            ),
            ("Target.setDiscoverTargets", json!({ "discover": true })),
        ] {
            next_cmd_id += 1;
            ws.send(Message::Text(
                json!({ "id": next_cmd_id, "method": method, "params": params })
                    .to_string()
                    .into(),
            ))
            .await
            .map_err(|e| GenioError::Capture {
                code: "CDP_ENABLE_FAILED".to_string(),
                user_message: "Không bật được Target auto-attach qua CDP.".to_string(),
                technical_detail: e.to_string(),
            })?;
        }
        next_cmd_id += 1;
        get_targets_cmd_id = Some(next_cmd_id);
        let _ = ws
            .send(Message::Text(
                json!({ "id": next_cmd_id, "method": "Target.getTargets" })
                    .to_string()
                    .into(),
            ))
            .await;
    } else {
        next_cmd_id += 1;
        ws.send(Message::Text(
            json!({
                "id": next_cmd_id,
                "method": "Network.enable",
                "params": {
                    "maxTotalBufferSize": 104_857_600,
                    "maxResourceBufferSize": 52_428_800
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .map_err(|e| GenioError::Capture {
            code: "CDP_ENABLE_FAILED".to_string(),
            user_message: "Không bật được Network listener qua CDP.".to_string(),
            technical_detail: e.to_string(),
        })?;
        page_sessions.insert(String::new(), config.target_url.clone());
        if config.popup_enabled {
            send_cdp_cmd(&mut ws, &mut next_cmd_id, None, "Page.enable", json!({})).await;
            send_cdp_cmd(&mut ws, &mut next_cmd_id, None, "Runtime.enable", json!({})).await;
            send_cdp_cmd(
                &mut ws,
                &mut next_cmd_id,
                None,
                "Page.addScriptToEvaluateOnNewDocument",
                json!({ "source": POPUP_SCRIPT }),
            )
            .await;
            let state_opt = popup_rx.borrow().clone();
            if state_opt.is_some() {
                let expr = build_popup_eval_expr(state_opt.as_ref());
                send_cdp_cmd(
                    &mut ws,
                    &mut next_cmd_id,
                    None,
                    "Runtime.evaluate",
                    json!({ "expression": expr, "silent": true }),
                )
                .await;
            }
        }
    }

    let _ = state_tx.send(CaptureState::Listening).await;
    logs.push(
        LogLevel::Info,
        "Browser",
        None,
        &format!(
            "CDP listening on loopback port {port} (browser_ws={is_browser_ws}, popup={})",
            config.popup_enabled
        ),
    );

    let mut attached_targets: HashSet<String> = HashSet::new();
    let mut enabled_sessions: HashSet<String> = HashSet::new();
    let mut loading_requests: HashMap<(String, String), String> = HashMap::new();
    let mut pending_bodies: HashMap<u64, String> = HashMap::new();

    loop {
        let popup_changed = async {
            if config.popup_enabled {
                let _ = popup_rx.changed().await;
            } else {
                std::future::pending::<()>().await;
            }
        };

        let msg = tokio::select! {
            _ = cancel.cancelled() => {
                if config.popup_enabled {
                    let sids: Vec<String> = page_sessions
                        .iter()
                        .filter(|(_, u)| is_allowed_page_url(u, &config.allowed_domains))
                        .map(|(s, _)| s.clone())
                        .collect();
                    for sid in sids {
                        send_cdp_cmd(
                            &mut ws,
                            &mut next_cmd_id,
                            Some(sid.as_str()),
                            "Runtime.evaluate",
                            json!({ "expression": POPUP_DESTROY_EXPR, "silent": true }),
                        )
                        .await;
                    }
                }
                break;
            }
            _ = popup_changed => {
                let state_opt = popup_rx.borrow().clone();
                let expr = build_popup_eval_expr(state_opt.as_ref());
                let sids: Vec<String> = page_sessions
                    .iter()
                    .filter(|(_, u)| is_allowed_page_url(u, &config.allowed_domains))
                    .map(|(s, _)| s.clone())
                    .collect();
                for sid in sids {
                    send_cdp_cmd(
                        &mut ws,
                        &mut next_cmd_id,
                        Some(sid.as_str()),
                        "Runtime.evaluate",
                        json!({ "expression": expr, "silent": true }),
                    )
                    .await;
                }
                continue;
            }
            m = ws.next() => m,
        };

        let Some(Ok(frame)) = msg else {
            break;
        };

        let Message::Text(txt) = frame else {
            continue;
        };

        let Ok(val) = serde_json::from_str::<Value>(&txt) else {
            continue;
        };

        if let Some(method) = val.get("method").and_then(Value::as_str) {
            let session_id = val
                .get("sessionId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let params = &val["params"];

            match method {
                "Target.targetCreated" | "Target.targetInfoChanged" if is_browser_ws => {
                    let tinfo = &params["targetInfo"];
                    if should_attach_target(tinfo)
                        && let Some(tid) = tinfo.get("targetId").and_then(Value::as_str)
                        && attached_targets.insert(tid.to_string())
                    {
                        next_cmd_id += 1;
                        let cmd = json!({
                            "id": next_cmd_id,
                            "method": "Target.attachToTarget",
                            "params": { "targetId": tid, "flatten": true }
                        });
                        let _ = ws.send(Message::Text(cmd.to_string().into())).await;
                    }
                }
                "Target.attachedToTarget" if is_browser_ws => {
                    let tinfo = &params["targetInfo"];
                    if let Some(tid) = tinfo.get("targetId").and_then(Value::as_str) {
                        attached_targets.insert(tid.to_string());
                    }
                    if let Some(sid) = params.get("sessionId").and_then(Value::as_str)
                        && should_attach_target(tinfo)
                        && enabled_sessions.insert(sid.to_string())
                    {
                        send_cdp_cmd(
                            &mut ws,
                            &mut next_cmd_id,
                            Some(sid),
                            "Network.enable",
                            json!({
                                "maxTotalBufferSize": 104_857_600,
                                "maxResourceBufferSize": 52_428_800
                            }),
                        )
                        .await;

                        let ttype = tinfo.get("type").and_then(Value::as_str).unwrap_or("");
                        let turl = tinfo
                            .get("url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if ttype == "page" {
                            page_sessions.insert(sid.to_string(), turl.clone());
                            if config.popup_enabled {
                                send_cdp_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    Some(sid),
                                    "Page.enable",
                                    json!({}),
                                )
                                .await;
                                send_cdp_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    Some(sid),
                                    "Runtime.enable",
                                    json!({}),
                                )
                                .await;
                                send_cdp_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    Some(sid),
                                    "Page.addScriptToEvaluateOnNewDocument",
                                    json!({ "source": POPUP_SCRIPT }),
                                )
                                .await;
                                if is_allowed_page_url(&turl, &config.allowed_domains) {
                                    let state_opt = popup_rx.borrow().clone();
                                    if state_opt.is_some() {
                                        let expr = build_popup_eval_expr(state_opt.as_ref());
                                        send_cdp_cmd(
                                            &mut ws,
                                            &mut next_cmd_id,
                                            Some(sid),
                                            "Runtime.evaluate",
                                            json!({ "expression": expr, "silent": true }),
                                        )
                                        .await;
                                    }
                                }
                            }
                        }
                    }
                }
                "Page.frameNavigated" if config.popup_enabled => {
                    let frame = &params["frame"];
                    if frame.get("parentId").is_none()
                        && let Some(new_url) = frame.get("url").and_then(Value::as_str)
                    {
                        page_sessions.insert(session_id.clone(), new_url.to_string());
                        if is_allowed_page_url(new_url, &config.allowed_domains) {
                            let state_opt = popup_rx.borrow().clone();
                            if state_opt.is_some() {
                                let expr = build_popup_eval_expr(state_opt.as_ref());
                                send_cdp_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    Some(session_id.as_str()),
                                    "Runtime.evaluate",
                                    json!({ "expression": expr, "silent": true }),
                                )
                                .await;
                            }
                        }
                    }
                }
                "Page.navigatedWithinDocument" if config.popup_enabled => {
                    if let Some(new_url) = params.get("url").and_then(Value::as_str) {
                        page_sessions.insert(session_id.clone(), new_url.to_string());
                        if is_allowed_page_url(new_url, &config.allowed_domains) {
                            let state_opt = popup_rx.borrow().clone();
                            if state_opt.is_some() {
                                let expr = build_popup_eval_expr(state_opt.as_ref());
                                send_cdp_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    Some(session_id.as_str()),
                                    "Runtime.evaluate",
                                    json!({ "expression": expr, "silent": true }),
                                )
                                .await;
                            }
                        }
                    }
                }
                "Page.loadEventFired" | "Page.domContentLoaded" if config.popup_enabled => {
                    if let Some(u) = page_sessions.get(&session_id)
                        && is_allowed_page_url(u, &config.allowed_domains)
                    {
                        let state_opt = popup_rx.borrow().clone();
                        if state_opt.is_some() {
                            let expr = build_popup_eval_expr(state_opt.as_ref());
                            send_cdp_cmd(
                                &mut ws,
                                &mut next_cmd_id,
                                Some(session_id.as_str()),
                                "Runtime.evaluate",
                                json!({ "expression": expr, "silent": true }),
                            )
                            .await;
                        }
                    }
                }
                "Target.detachedFromTarget" => {
                    if let Some(sid) = params.get("sessionId").and_then(Value::as_str) {
                        enabled_sessions.remove(sid);
                        page_sessions.remove(sid);
                        loading_requests.retain(|(s, _), _| s != sid);
                    }
                    if let Some(tid) = params.get("targetId").and_then(Value::as_str) {
                        attached_targets.remove(tid);
                    }
                }
                "Network.responseReceived" => {
                    if let Some((req_id, clean_url)) =
                        should_capture_response(params, &config.allowed_domains)
                    {
                        if loading_requests.len() > 512 {
                            loading_requests.clear();
                        }
                        loading_requests.insert((session_id, req_id), clean_url);
                    }
                }
                "Network.loadingFinished" => {
                    if let Some(req_id) = params.get("requestId").and_then(Value::as_str)
                        && let Some(clean_url) =
                            loading_requests.remove(&(session_id.clone(), req_id.to_string()))
                    {
                        next_cmd_id += 1;
                        pending_bodies.insert(next_cmd_id, clean_url);
                        let mut cmd = json!({
                            "id": next_cmd_id,
                            "method": "Network.getResponseBody",
                            "params": { "requestId": req_id }
                        });
                        if !session_id.is_empty() {
                            cmd["sessionId"] = Value::String(session_id);
                        }
                        let _ = ws.send(Message::Text(cmd.to_string().into())).await;
                    }
                }
                "Network.loadingFailed" => {
                    if let Some(req_id) = params.get("requestId").and_then(Value::as_str)
                        && let Some(clean_url) =
                            loading_requests.remove(&(session_id, req_id.to_string()))
                    {
                        let err_txt = params
                            .get("errorText")
                            .and_then(Value::as_str)
                            .unwrap_or("loading failed");
                        logs.push(
                            LogLevel::Warn,
                            "Browser",
                            None,
                            &format!("CDP request failed for {clean_url}: {err_txt}"),
                        );
                    }
                }
                _ => {}
            }
        } else if let Some(cmd_id) = val.get("id").and_then(Value::as_u64) {
            if Some(cmd_id) == get_targets_cmd_id
                && let Some(infos) = val["result"].get("targetInfos").and_then(Value::as_array)
            {
                let mut has_target_tab = false;
                for tinfo in infos {
                    let u = tinfo.get("url").and_then(Value::as_str).unwrap_or("");
                    if is_allowed_page_url(u, &config.allowed_domains) {
                        has_target_tab = true;
                    }
                    if should_attach_target(tinfo)
                        && let Some(tid) = tinfo.get("targetId").and_then(Value::as_str)
                        && attached_targets.insert(tid.to_string())
                    {
                        next_cmd_id += 1;
                        let cmd = json!({
                            "id": next_cmd_id,
                            "method": "Target.attachToTarget",
                            "params": { "targetId": tid, "flatten": true }
                        });
                        let _ = ws.send(Message::Text(cmd.to_string().into())).await;
                    }
                }
                if open_target_if_reused && !has_target_tab {
                    next_cmd_id += 1;
                    let cmd = json!({
                        "id": next_cmd_id,
                        "method": "Target.createTarget",
                        "params": { "url": config.target_url }
                    });
                    let _ = ws.send(Message::Text(cmd.to_string().into())).await;
                }
            } else if let Some(source_url) = pending_bodies.remove(&cmd_id) {
                if let Some(err) = val.get("error") {
                    let msg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("CDP error");
                    logs.push(
                        LogLevel::Warn,
                        "Browser",
                        None,
                        &format!("getResponseBody error for {source_url}: {msg}"),
                    );
                    continue;
                }

                let Some(body) = val["result"].get("body").and_then(Value::as_str) else {
                    continue;
                };
                let is_b64 = val["result"]
                    .get("base64Encoded")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let raw_bytes = if is_b64 {
                    match base64::engine::general_purpose::STANDARD.decode(body) {
                        Ok(decoded) => decoded,
                        Err(e) => {
                            logs.push(
                                LogLevel::Warn,
                                "Browser",
                                None,
                                &format!("Invalid base64 CDP body for {source_url}: {e}"),
                            );
                            continue;
                        }
                    }
                } else {
                    body.as_bytes().to_vec()
                };

                if raw_bytes.len() <= config.max_payload_bytes {
                    let _ = state_tx.send(CaptureState::PayloadReceived).await;
                    let _ = payload_tx
                        .send(CapturedPayload {
                            capture_id: Uuid::new_v4(),
                            source: CaptureSource::BrowserCdp,
                            source_url: Some(source_url),
                            captured_at: Utc::now(),
                            raw_bytes,
                        })
                        .await;
                    let _ = state_tx.send(CaptureState::Listening).await;
                } else {
                    logs.push(
                        LogLevel::Warn,
                        "Browser",
                        None,
                        &format!("Ignored oversized CDP response body for {source_url}"),
                    );
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn parses_devtools_active_port_and_enforces_loopback_ws() {
        let parsed = parse_devtools_active_port_content("42195\n/devtools/browser/abc-123\n")
            .expect("valid DevToolsActivePort");
        assert_eq!(parsed.port, 42195);
        assert_eq!(parsed.ws_path.as_deref(), Some("/devtools/browser/abc-123"));
        assert!(parse_devtools_active_port_content("0\n/devtools/browser/x").is_none());
        assert!(parse_devtools_active_port_content("").is_none());

        assert!(is_loopback_ws_url("ws://127.0.0.1:9222/devtools/browser/x"));
        assert!(is_loopback_ws_url("ws://localhost:9222/devtools/browser/x"));
        assert!(!is_loopback_ws_url("ws://0.0.0.0:9222/devtools/browser/x"));
        assert!(!is_loopback_ws_url(
            "ws://192.168.1.10:9222/devtools/browser/x"
        ));
        assert!(!is_loopback_ws_url("http://127.0.0.1:9222/json/version"));
    }

    #[test]
    fn allowlists_ioe_and_api_edu_domains_without_query_token_match() {
        let allowed = vec![
            "ioe.vn".to_string(),
            "api-edu.go.vn".to_string(),
            "go.vn".to_string(),
            "vtconline.vn".to_string(),
        ];
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/game/getinfo",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v3/thithu/getExamThiThuInfo",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://ioe.vn/api/GetInfo?v=1",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/game/getListQuestion",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/round/getround",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/thithu/getinfo",
            &allowed
        ));
        assert!(is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v4/future-game/fetch",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/thithu/endgame",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://api-edu.go.vn/user-service/v2/getinfo",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/game/answercheck",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://api-edu.go.vn/ioe-service/v2/game/sendAnswer",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://evil.example.com/getinfo",
            &allowed
        ));
        assert!(!is_target_response_url(
            "https://ioe.vn/trang-chu?redirectUrl=https://api-edu.go.vn/getinfo",
            &allowed
        ));
        assert!(!is_target_response_url("file:///C:/getinfo.json", &allowed));
        assert!(is_allowed_page_url("https://ioe.vn/lam-bai/1", &allowed));
        assert!(!is_allowed_page_url("https://example.com/", &allowed));
        assert_eq!(
            sanitize_url_for_log("https://api-edu.go.vn/ioe-service/v2/game/getinfo?token=SECRET"),
            "https://api-edu.go.vn/ioe-service/v2/game/getinfo"
        );
    }

    #[tokio::test]
    async fn cdp_waits_for_loading_finished_skips_preflight_and_decodes_base64() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();

            for _ in 0..3 {
                let _ = ws.next().await;
            }

            let _ = ws
                .send(Message::Text(
                    json!({
                        "method": "Target.attachedToTarget",
                        "params": {
                            "sessionId": "TAB-1",
                            "targetInfo": {
                                "targetId": "T-1",
                                "type": "page",
                                "url": "https://ioe.vn/lam-bai/thanh-pho-xanh/?token=SECRET"
                            }
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await;

            let _ = ws.next().await;

            let _ = ws
                .send(Message::Text(
                    json!({
                        "method": "Network.responseReceived",
                        "sessionId": "TAB-1",
                        "params": {
                            "requestId": "req-pre",
                            "type": "Preflight",
                            "response": {
                                "url": "https://api-edu.go.vn/ioe-service/v2/game/getinfo",
                                "status": 204,
                                "mimeType": ""
                            }
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await;

            let _ = ws
                .send(Message::Text(
                    json!({
                        "method": "Network.responseReceived",
                        "sessionId": "TAB-1",
                        "params": {
                            "requestId": "req-real",
                            "type": "XHR",
                            "response": {
                                "url": "https://api-edu.go.vn/ioe-service/v2/game/getinfo?token=SECRET123",
                                "status": 200,
                                "mimeType": "application/json"
                            }
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await;

            let _ = ws
                .send(Message::Text(
                    json!({
                        "method": "Network.loadingFinished",
                        "sessionId": "TAB-1",
                        "params": { "requestId": "req-real" }
                    })
                    .to_string()
                    .into(),
                ))
                .await;

            if let Some(Ok(Message::Text(cmd_txt))) = ws.next().await {
                let cmd: Value = serde_json::from_str(&cmd_txt).unwrap();
                assert_eq!(cmd["method"], "Network.getResponseBody");
                assert_eq!(cmd["sessionId"], "TAB-1");
                assert_eq!(cmd["params"]["requestId"], "req-real");
                let b64 = base64::engine::general_purpose::STANDARD
                    .encode(br#"{"code":0,"data":{"game":{"question":[{"id":1}]}}}"#);
                let _ = ws
                    .send(Message::Text(
                        json!({
                            "id": cmd["id"],
                            "result": {
                                "body": b64,
                                "base64Encoded": true
                            }
                        })
                        .to_string()
                        .into(),
                    ))
                    .await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        });

        let (ws_client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}"))
            .await
            .unwrap();
        let (state_tx, _state_rx) = mpsc::channel(16);
        let (payload_tx, mut payload_rx) = mpsc::channel(4);
        let (_popup_tx, popup_rx) = watch::channel(None);
        let cancel = CancellationToken::new();
        let logs = RedactedLogStore::new(50);
        let cfg = CaptureConfig {
            browser_preference: "auto".into(),
            custom_browser_path: None,
            profile_dir: std::env::temp_dir(),
            target_url: "https://ioe.vn/trang-chu".into(),
            allowed_domains: vec!["ioe.vn".into(), "api-edu.go.vn".into()],
            max_payload_bytes: 1024 * 1024,
            popup_enabled: false,
        };

        let cancel_clone = cancel.clone();
        let handle = tokio::spawn(async move {
            let _ = drive_cdp_ws(
                ws_client,
                true,
                false,
                addr.port(),
                cfg,
                state_tx,
                payload_tx,
                popup_rx,
                cancel_clone,
                logs,
            )
            .await;
        });

        let payload = tokio::time::timeout(Duration::from_secs(3), payload_rx.recv())
            .await
            .expect("should capture payload")
            .expect("payload present");
        assert_eq!(
            payload.source_url.as_deref(),
            Some("https://api-edu.go.vn/ioe-service/v2/game/getinfo")
        );
        let parsed: Value = serde_json::from_slice(&payload.raw_bytes).unwrap();
        assert_eq!(parsed["code"], 0);
        cancel.cancel();
        let _ = handle.await;
    }

    #[tokio::test]
    async fn cdp_injects_popup_script_and_pushes_answer_state_to_ioe_tab() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, mut seen_rx) = mpsc::channel::<String>(8);

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();

            for _ in 0..3 {
                let _ = ws.next().await;
            }

            let _ = ws
                .send(Message::Text(
                    json!({
                        "method": "Target.attachedToTarget",
                        "params": {
                            "sessionId": "IOE-PAGE",
                            "targetInfo": {
                                "targetId": "T-IOE",
                                "type": "page",
                                "url": "https://ioe.vn/lam-bai/thanh-pho-xanh/?token=SECRET"
                            }
                        }
                    })
                    .to_string()
                    .into(),
                ))
                .await;

            while let Some(Ok(Message::Text(cmd_txt))) = ws.next().await {
                let _ = seen_tx.send(cmd_txt.to_string()).await;
                if cmd_txt.contains("setState") && cmd_txt.contains("C. for") {
                    break;
                }
            }
        });

        let (ws_client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}"))
            .await
            .unwrap();
        let (state_tx, _state_rx) = mpsc::channel(16);
        let (payload_tx, _payload_rx) = mpsc::channel(4);
        let (popup_tx, popup_rx) = watch::channel(Some(BrowserPopupState::default()));
        let cancel = CancellationToken::new();
        let logs = RedactedLogStore::new(50);
        let cfg = CaptureConfig {
            browser_preference: "auto".into(),
            custom_browser_path: None,
            profile_dir: std::env::temp_dir(),
            target_url: "https://ioe.vn/trang-chu".into(),
            allowed_domains: vec!["ioe.vn".into(), "api-edu.go.vn".into()],
            max_payload_bytes: 1024 * 1024,
            popup_enabled: true,
        };

        let cancel_clone = cancel.clone();
        let handle = tokio::spawn(async move {
            let _ = drive_cdp_ws(
                ws_client,
                true,
                false,
                addr.port(),
                cfg,
                state_tx,
                payload_tx,
                popup_rx,
                cancel_clone,
                logs,
            )
            .await;
        });

        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = popup_tx.send(Some(BrowserPopupState {
            exam_key: "exam-1".into(),
            status: "ready".into(),
            title: "Thành phố xanh".into(),
            subtitle: "1/1 hợp lệ • 210 ms".into(),
            shared_passage: String::new(),
            progress_pct: 100,
            items: vec![BrowserPopupItem {
                question_id: "q-1".into(),
                index: 1,
                prompt: "She was quite unprepared ... the news.".into(),
                answer: "C. for".into(),
                note: "unprepared for".into(),
                valid: true,
                kind_label: "Trắc nghiệm".into(),
                ..Default::default()
            }],
        }));

        let mut saw_new_doc = false;
        let mut saw_solved_eval = false;
        for _ in 0..10 {
            if let Ok(Some(cmd)) =
                tokio::time::timeout(Duration::from_secs(2), seen_rx.recv()).await
            {
                if cmd.contains("Page.addScriptToEvaluateOnNewDocument") {
                    saw_new_doc = true;
                }
                if cmd.contains("Runtime.evaluate") && cmd.contains("C. for") {
                    saw_solved_eval = true;
                    break;
                }
            }
        }
        assert!(saw_new_doc);
        assert!(saw_solved_eval);
        cancel.cancel();
        let _ = handle.await;
    }
}
