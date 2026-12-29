use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use base64::Engine as _;
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use genio_domain::{CaptureSource, CaptureState, CapturedPayload, GenioError};
use genio_platform::{
    BrowserCandidate, configure_isolated_process_group, set_private_dir_permissions,
    terminate_child_tree,
};
use genio_telemetry::{LogLevel, RedactedLogStore};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::{
    BrowserPopupState, CaptureConfig, POPUP_DESTROY_EXPR, POPUP_SCRIPT, build_popup_eval_expr,
    is_allowed_page_url, is_loopback_ws_url, is_target_response_url, sanitize_url_for_log,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BidiEndpoint {
    pub port: u16,
    pub ws_url: String,
}

pub(crate) fn firefox_profile_dir(base_profile_dir: &Path) -> PathBuf {
    base_profile_dir.with_file_name("browser-profile-firefox")
}

pub(crate) fn parse_bidi_server_json(content: &str) -> Option<BidiEndpoint> {
    let val: Value = serde_json::from_str(content).ok()?;
    let host = val.get("ws_host").and_then(Value::as_str)?.trim();
    let port_u64 = val.get("ws_port").and_then(Value::as_u64)?;
    let port = u16::try_from(port_u64).ok()?;
    if port == 0 {
        return None;
    }
    let formatted_host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let ws_url = format!("ws://{formatted_host}:{port}/session");
    if !is_loopback_ws_url(&ws_url) {
        return None;
    }
    Some(BidiEndpoint { port, ws_url })
}

pub(crate) fn parse_bidi_stderr_line(line: &str) -> Option<BidiEndpoint> {
    let marker = "WebDriver BiDi listening on ";
    let idx = line.find(marker)?;
    let raw = line[idx + marker.len()..].split_whitespace().next()?.trim();
    let parsed = Url::parse(raw).ok()?;
    let port = parsed.port()?;
    if port == 0 {
        return None;
    }
    let host = parsed.host_str()?;
    let formatted_host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let ws_url = format!("ws://{formatted_host}:{port}/session");
    if !is_loopback_ws_url(&ws_url) {
        return None;
    }
    Some(BidiEndpoint { port, ws_url })
}

fn read_bidi_server_file(ff_profile: &Path) -> Option<BidiEndpoint> {
    let path = ff_profile.join("WebDriverBiDiServer.json");
    let content = std::fs::read_to_string(path).ok()?;
    parse_bidi_server_json(&content)
}

pub(crate) async fn probe_existing_bidi_endpoint(ff_profile: &Path) -> Option<BidiEndpoint> {
    let ep = read_bidi_server_file(ff_profile)?;
    let addr = ("127.0.0.1", ep.port);
    match tokio::time::timeout(Duration::from_millis(500), TcpStream::connect(addr)).await {
        Ok(Ok(_)) => Some(ep),
        _ => None,
    }
}

pub(crate) async fn launch_firefox_bidi(
    candidate: &BrowserCandidate,
    ff_profile: &Path,
    cancel: &CancellationToken,
) -> Result<(BidiEndpoint, Child), GenioError> {
    std::fs::create_dir_all(ff_profile).map_err(|e| GenioError::Capture {
        code: "PROFILE_DIR_FAILED".to_string(),
        user_message: "Không thể tạo thư mục profile riêng cho Firefox Minato IOE.".to_string(),
        technical_detail: e.to_string(),
    })?;
    let _ = set_private_dir_permissions(ff_profile);

    let stale_file = ff_profile.join("WebDriverBiDiServer.json");
    let _ = std::fs::remove_file(&stale_file);

    let mut cmd = Command::new(&candidate.executable_path);
    cmd.arg("--no-remote")
        .arg("--profile")
        .arg(ff_profile)
        .arg("--remote-debugging-port")
        .arg("0")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    configure_isolated_process_group(&mut cmd);

    let mut child = cmd.spawn().map_err(|e| GenioError::Capture {
        code: "BROWSER_SPAWN_FAILED".to_string(),
        user_message: format!("Không thể khởi chạy {}.", candidate.display_name),
        technical_detail: e.to_string(),
    })?;

    let (stderr_tx, mut stderr_rx) = oneshot::channel::<BidiEndpoint>();
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut tx_opt = Some(stderr_tx);
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(ep) = parse_bidi_stderr_line(&line)
                    && let Some(tx) = tx_opt.take()
                {
                    let _ = tx.send(ep);
                }
            }
        });
    }

    for _ in 0..125 {
        if cancel.is_cancelled() {
            terminate_child_tree(&mut child, Duration::from_secs(2)).await;
            return Err(GenioError::Capture {
                code: "BIDI_CANCELLED".to_string(),
                user_message: "Đã hủy kết nối trình duyệt.".to_string(),
                technical_detail: "cancelled while waiting for Firefox WebDriver BiDi".to_string(),
            });
        }
        if let Some(ep) = read_bidi_server_file(ff_profile) {
            return Ok((ep, child));
        }
        if let Ok(ep) = stderr_rx.try_recv() {
            return Ok((ep, child));
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(GenioError::Capture {
                code: "BROWSER_EXITED_EARLY".to_string(),
                user_message:
                    "Firefox đóng trước khi mở cổng WebDriver BiDi. Hãy thử khởi động lại capture."
                        .to_string(),
                technical_detail: format!("firefox exited early with status {status}"),
            });
        }
        tokio::select! {
            _ = cancel.cancelled() => {
                terminate_child_tree(&mut child, Duration::from_secs(2)).await;
                return Err(GenioError::Capture {
                    code: "BIDI_CANCELLED".to_string(),
                    user_message: "Đã hủy kết nối trình duyệt.".to_string(),
                    technical_detail: "cancelled while waiting for Firefox WebDriver BiDi"
                        .to_string(),
                });
            }
            res = &mut stderr_rx => {
                if let Ok(ep) = res {
                    return Ok((ep, child));
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }

    terminate_child_tree(&mut child, Duration::from_secs(2)).await;
    Err(GenioError::Capture {
        code: "BIDI_PORT_TIMEOUT".to_string(),
        user_message:
            "Firefox không mở cổng WebDriver BiDi trong thời gian chờ. Hãy kiểm tra phiên bản Firefox (>= 129) hoặc dùng Import JSON."
                .to_string(),
        technical_detail: "timed out waiting for Firefox WebDriver BiDi endpoint".to_string(),
    })
}

fn should_capture_bidi_response(
    params: &Value,
    allowed_domains: &[String],
) -> Option<(String, String)> {
    let request = params.get("request")?;
    let req_id = request.get("request").and_then(Value::as_str)?.to_string();
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    if method.eq_ignore_ascii_case("OPTIONS") {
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
        && let Some(headers) = response.get("headers").and_then(Value::as_array)
    {
        for h in headers {
            if h.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.eq_ignore_ascii_case("content-type"))
                && let Some(v) = h.pointer("/value/value").and_then(Value::as_str)
            {
                mime = v.to_ascii_lowercase();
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

async fn send_bidi_cmd<S>(ws: &mut S, next_cmd_id: &mut u64, method: &str, params: Value) -> u64
where
    S: futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    *next_cmd_id += 1;
    let id = *next_cmd_id;
    let cmd = json!({
        "id": id,
        "method": method,
        "params": params
    });
    let _ = ws.send(Message::Text(cmd.to_string().into())).await;
    id
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_bidi_loop(
    endpoint: BidiEndpoint,
    config: CaptureConfig,
    state_tx: mpsc::Sender<CaptureState>,
    payload_tx: mpsc::Sender<CapturedPayload>,
    popup_rx: watch::Receiver<Option<BrowserPopupState>>,
    cancel: CancellationToken,
    logs: RedactedLogStore,
) -> Result<(), GenioError> {
    if !is_loopback_ws_url(&endpoint.ws_url) {
        return Err(GenioError::Capture {
            code: "BIDI_NON_LOOPBACK_REJECTED".to_string(),
            user_message: "Đã chặn kết nối WebDriver BiDi ngoài loopback vì lý do bảo mật."
                .to_string(),
            technical_detail: format!(
                "refused non-loopback BiDi ws url: {}",
                sanitize_url_for_log(&endpoint.ws_url)
            ),
        });
    }

    let mut ws_opt = None;
    for _ in 0..20 {
        if cancel.is_cancelled() {
            return Ok(());
        }
        match tokio_tungstenite::connect_async(&endpoint.ws_url).await {
            Ok((ws, _)) => {
                ws_opt = Some(ws);
                break;
            }
            Err(_) => {
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                }
            }
        }
    }

    let ws = ws_opt.ok_or_else(|| GenioError::Capture {
        code: "BIDI_WS_FAILED".to_string(),
        user_message:
            "Không kết nối được WebSocket WebDriver BiDi của Firefox. Hãy thử lại hoặc dùng Import JSON."
                .to_string(),
        technical_detail: format!(
            "failed to connect WebDriver BiDi WebSocket on 127.0.0.1:{}",
            endpoint.port
        ),
    })?;

    drive_bidi_ws(
        ws,
        endpoint.port,
        config,
        state_tx,
        payload_tx,
        popup_rx,
        cancel,
        logs,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn drive_bidi_ws<S>(
    mut ws: S,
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
    let mut next_cmd_id = 0u64;
    let session_cmd_id = send_bidi_cmd(
        &mut ws,
        &mut next_cmd_id,
        "session.new",
        json!({ "capabilities": {} }),
    )
    .await;

    // Wait for session.new handshake before issuing module commands.
    let session_ready = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(frame)) = ws.next().await {
            let Message::Text(txt) = frame else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&txt) else {
                continue;
            };
            if val.get("id").and_then(Value::as_u64) == Some(session_cmd_id) {
                if val.get("type").and_then(Value::as_str) == Some("error") {
                    let msg = val
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("WebDriver BiDi session.new failed");
                    return Err(GenioError::Capture {
                        code: "BIDI_SESSION_FAILED".to_string(),
                        user_message:
                            "Không tạo được phiên WebDriver BiDi trên Firefox. Hãy đóng cửa sổ Firefox Minato IOE cũ rồi thử lại."
                                .to_string(),
                        technical_detail: msg.to_string(),
                    });
                }
                return Ok(());
            }
        }
        Err(GenioError::Capture {
            code: "BIDI_SESSION_CLOSED".to_string(),
            user_message: "Kết nối WebDriver BiDi bị đóng trước khi sẵn sàng.".to_string(),
            technical_detail: "BiDi WebSocket closed during session.new".to_string(),
        })
    })
    .await;

    match session_ready {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            return Err(GenioError::Capture {
                code: "BIDI_SESSION_TIMEOUT".to_string(),
                user_message: "Hết thời gian tạo phiên WebDriver BiDi trên Firefox.".to_string(),
                technical_detail: "timed out waiting for BiDi session.new".to_string(),
            });
        }
    }

    let max_encoded = config.max_payload_bytes.clamp(1_048_576, 52_428_800);
    let collector_cmd_id = send_bidi_cmd(
        &mut ws,
        &mut next_cmd_id,
        "network.addDataCollector",
        json!({
            "dataTypes": ["response"],
            "maxEncodedDataSize": max_encoded
        }),
    )
    .await;

    let _ = send_bidi_cmd(
        &mut ws,
        &mut next_cmd_id,
        "session.subscribe",
        json!({
            "events": [
                "network.responseCompleted",
                "browsingContext.domContentLoaded",
                "browsingContext.load",
                "browsingContext.fragmentNavigated",
                "browsingContext.contextCreated",
                "browsingContext.contextDestroyed"
            ]
        }),
    )
    .await;

    if config.popup_enabled {
        let preload_fn = format!("() => {{\n{POPUP_SCRIPT}\n}}");
        let _ = send_bidi_cmd(
            &mut ws,
            &mut next_cmd_id,
            "script.addPreloadScript",
            json!({ "functionDeclaration": preload_fn }),
        )
        .await;
    }

    let get_tree_cmd_id = send_bidi_cmd(
        &mut ws,
        &mut next_cmd_id,
        "browsingContext.getTree",
        json!({}),
    )
    .await;

    let _ = state_tx.send(CaptureState::Listening).await;
    logs.push(
        LogLevel::Info,
        "Browser",
        None,
        &format!(
            "WebDriver BiDi listening on loopback port {port} (popup={})",
            config.popup_enabled
        ),
    );

    let mut collector_id: Option<String> = None;
    let mut contexts: HashMap<String, String> = HashMap::new();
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
                    let target_ctxs: Vec<String> = contexts
                        .iter()
                        .filter(|(_, u)| is_allowed_page_url(u, &config.allowed_domains))
                        .map(|(c, _)| c.clone())
                        .collect();
                    for ctx_id in target_ctxs {
                        let _ = send_bidi_cmd(
                            &mut ws,
                            &mut next_cmd_id,
                            "script.evaluate",
                            json!({
                                "expression": POPUP_DESTROY_EXPR,
                                "target": { "context": ctx_id },
                                "awaitPromise": false
                            }),
                        )
                        .await;
                    }
                }
                let _ = send_bidi_cmd(&mut ws, &mut next_cmd_id, "session.end", json!({})).await;
                let _ = ws.flush().await;
                let _ = ws.close().await;
                break;
            }
            _ = popup_changed => {
                let state_opt = popup_rx.borrow().clone();
                let expr = build_popup_eval_expr(state_opt.as_ref());
                let target_ctxs: Vec<String> = contexts
                    .iter()
                    .filter(|(_, u)| is_allowed_page_url(u, &config.allowed_domains))
                    .map(|(c, _)| c.clone())
                    .collect();
                for ctx_id in target_ctxs {
                    let _ = send_bidi_cmd(
                        &mut ws,
                        &mut next_cmd_id,
                        "script.evaluate",
                        json!({
                            "expression": expr,
                            "target": { "context": ctx_id },
                            "awaitPromise": false
                        }),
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

        let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        if msg_type == "event" {
            let method = val.get("method").and_then(Value::as_str).unwrap_or("");
            let params = &val["params"];

            match method {
                "browsingContext.contextCreated" => {
                    if params.get("parent").is_none_or(Value::is_null)
                        && let Some(ctx_id) = params.get("context").and_then(Value::as_str)
                    {
                        let url = params
                            .get("url")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        contexts.insert(ctx_id.to_string(), url);
                    }
                }
                "browsingContext.contextDestroyed" => {
                    if let Some(ctx_id) = params.get("context").and_then(Value::as_str) {
                        contexts.remove(ctx_id);
                    }
                }
                "browsingContext.domContentLoaded"
                | "browsingContext.load"
                | "browsingContext.fragmentNavigated" => {
                    if let Some(ctx_id) = params.get("context").and_then(Value::as_str)
                        && let Some(url) = params.get("url").and_then(Value::as_str)
                    {
                        let allowed_page = is_allowed_page_url(url, &config.allowed_domains);
                        if contexts.contains_key(ctx_id) {
                            contexts.insert(ctx_id.to_string(), url.to_string());
                        } else if allowed_page && params.get("parent").is_none_or(Value::is_null) {
                            contexts.insert(ctx_id.to_string(), url.to_string());
                        }
                        if config.popup_enabled && allowed_page && contexts.contains_key(ctx_id) {
                            let state_opt = popup_rx.borrow().clone();
                            if state_opt.is_some() {
                                let expr = build_popup_eval_expr(state_opt.as_ref());
                                let _ = send_bidi_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    "script.evaluate",
                                    json!({
                                        "expression": expr,
                                        "target": { "context": ctx_id },
                                        "awaitPromise": false
                                    }),
                                )
                                .await;
                            }
                        }
                    }
                }
                "network.responseCompleted" => {
                    if let Some((req_id, clean_url)) =
                        should_capture_bidi_response(params, &config.allowed_domains)
                    {
                        let mut get_params = json!({
                            "dataType": "response",
                            "request": req_id
                        });
                        if let Some(ref cid) = collector_id {
                            get_params["collector"] = Value::String(cid.clone());
                            get_params["disown"] = Value::Bool(true);
                        }
                        let cmd_id =
                            send_bidi_cmd(&mut ws, &mut next_cmd_id, "network.getData", get_params)
                                .await;
                        pending_bodies.insert(cmd_id, clean_url);
                    } else if let Some(ref cid) = collector_id
                        && let Some(req_id) = params
                            .pointer("/request/request")
                            .and_then(Value::as_str)
                    {
                        // Release non-target responses immediately so Firefox's collector buffer
                        // never fills up across long multi-round IOE sessions.
                        let _ = send_bidi_cmd(
                            &mut ws,
                            &mut next_cmd_id,
                            "network.disownData",
                            json!({
                                "dataType": "response",
                                "collector": cid,
                                "request": req_id
                            }),
                        )
                        .await;
                    }
                }
                _ => {}
            }
        } else if let Some(cmd_id) = val.get("id").and_then(Value::as_u64) {
            if cmd_id == collector_cmd_id {
                if msg_type == "error" {
                    let msg = val
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("network.addDataCollector failed");
                    logs.push(
                        LogLevel::Warn,
                        "Browser",
                        None,
                        &format!("Firefox BiDi collector warning: {msg}"),
                    );
                } else if let Some(cid) = val["result"].get("collector").and_then(Value::as_str) {
                    collector_id = Some(cid.to_string());
                }
            } else if cmd_id == get_tree_cmd_id
                && let Some(arr) = val["result"].get("contexts").and_then(Value::as_array)
            {
                let mut first_ctx: Option<String> = None;
                let mut has_target_tab = false;
                for entry in arr {
                    let Some(ctx_id) = entry.get("context").and_then(Value::as_str) else {
                        continue;
                    };
                    let url = entry
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if first_ctx.is_none() {
                        first_ctx = Some(ctx_id.to_string());
                    }
                    if is_allowed_page_url(&url, &config.allowed_domains) {
                        has_target_tab = true;
                        if config.popup_enabled {
                            let state_opt = popup_rx.borrow().clone();
                            if state_opt.is_some() {
                                let expr = build_popup_eval_expr(state_opt.as_ref());
                                let _ = send_bidi_cmd(
                                    &mut ws,
                                    &mut next_cmd_id,
                                    "script.evaluate",
                                    json!({
                                        "expression": expr,
                                        "target": { "context": ctx_id },
                                        "awaitPromise": false
                                    }),
                                )
                                .await;
                            }
                        }
                    }
                    contexts.insert(ctx_id.to_string(), url);
                }
                if !has_target_tab && let Some(ctx_id) = first_ctx {
                    let _ = send_bidi_cmd(
                        &mut ws,
                        &mut next_cmd_id,
                        "browsingContext.navigate",
                        json!({
                            "context": ctx_id,
                            "url": config.target_url,
                            "wait": "none"
                        }),
                    )
                    .await;
                }
            } else if let Some(source_url) = pending_bodies.remove(&cmd_id) {
                if msg_type == "error" {
                    let msg = val
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("BiDi error");
                    logs.push(
                        LogLevel::Warn,
                        "Browser",
                        None,
                        &format!("BiDi network.getData error for {source_url}: {msg}"),
                    );
                    continue;
                }

                let bytes_obj = &val["result"]["bytes"];
                let bytes_type = bytes_obj.get("type").and_then(Value::as_str).unwrap_or("");
                let Some(bytes_val) = bytes_obj.get("value").and_then(Value::as_str) else {
                    continue;
                };
                let raw_bytes = if bytes_type == "base64" {
                    match base64::engine::general_purpose::STANDARD.decode(bytes_val) {
                        Ok(decoded) => decoded,
                        Err(e) => {
                            logs.push(
                                LogLevel::Warn,
                                "Browser",
                                None,
                                &format!("Invalid base64 BiDi body for {source_url}: {e}"),
                            );
                            continue;
                        }
                    }
                } else {
                    bytes_val.as_bytes().to_vec()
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
                        &format!("Ignored oversized BiDi response body for {source_url}"),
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
    use crate::BrowserPopupItem;
    use tokio::net::TcpListener;

    #[test]
    fn parses_bidi_server_json_and_stderr_and_enforces_loopback() {
        let ep = parse_bidi_server_json(r#"{"ws_host":"127.0.0.1","ws_port":44145}"#)
            .expect("valid loopback BiDi server json");
        assert_eq!(ep.port, 44145);
        assert_eq!(ep.ws_url, "ws://127.0.0.1:44145/session");

        assert!(parse_bidi_server_json(r#"{"ws_host":"0.0.0.0","ws_port":44145}"#).is_none());
        assert!(parse_bidi_server_json(r#"{"ws_host":"127.0.0.1","ws_port":0}"#).is_none());

        let ep2 = parse_bidi_stderr_line("WebDriver BiDi listening on ws://127.0.0.1:36395")
            .expect("valid stderr line");
        assert_eq!(ep2.port, 36395);
        assert_eq!(ep2.ws_url, "ws://127.0.0.1:36395/session");
        let non_loopback = parse_bidi_stderr_line("WebDriver BiDi listening on ws://10.0.0.5:9222");
        assert!(non_loopback.is_none());
    }

    #[tokio::test]
    async fn bidi_captures_response_skips_options_injects_popup_and_ends_session() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, mut seen_rx) = mpsc::channel::<String>(16);

        let server_handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();

            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                let _ = seen_tx.send(txt.to_string()).await;
                let cmd: Value = serde_json::from_str(&txt).unwrap();
                let id = cmd["id"].as_u64().unwrap();
                let method = cmd["method"].as_str().unwrap_or("");
                match method {
                    "session.new" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "success",
                                    "id": id,
                                    "result": { "sessionId": "ff-sess-1", "capabilities": {} }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                    "network.addDataCollector" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "success",
                                    "id": id,
                                    "result": { "collector": "col-1" }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                    "session.subscribe"
                    | "script.addPreloadScript"
                    | "script.evaluate"
                    | "network.disownData" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({ "type": "success", "id": id, "result": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await;
                    }
                    "browsingContext.getTree" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "success",
                                    "id": id,
                                    "result": {
                                        "contexts": [{
                                            "context": "ctx-1",
                                            "url": "about:home",
                                            "parent": null
                                        }]
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                    "browsingContext.navigate" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({ "type": "success", "id": id, "result": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await;
                        // Emit DOM ready + OPTIONS preflight + real IOE JSON response
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "event",
                                    "method": "browsingContext.domContentLoaded",
                                    "params": {
                                        "context": "ctx-1",
                                        "url": "https://ioe.vn/lam-bai/1"
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "event",
                                    "method": "network.responseCompleted",
                                    "params": {
                                        "context": "ctx-1",
                                        "request": { "request": "req-opt", "method": "OPTIONS" },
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
                                    "type": "event",
                                    "method": "network.responseCompleted",
                                    "params": {
                                        "context": "ctx-1",
                                        "request": { "request": "req-ff-1", "method": "GET" },
                                        "response": {
                                            "url": "https://api-edu.go.vn/ioe-service/v2/game/getinfo?token=SECRET",
                                            "status": 200,
                                            "mimeType": "application/json"
                                        }
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                    "network.getData" => {
                        assert_eq!(cmd["params"]["request"], "req-ff-1");
                        assert_eq!(cmd["params"]["collector"], "col-1");
                        assert_eq!(cmd["params"]["disown"], true);
                        let _ = ws
                            .send(Message::Text(
                                json!({
                                    "type": "success",
                                    "id": id,
                                    "result": {
                                        "bytes": {
                                            "type": "string",
                                            "value": r#"{"code":0,"data":{"game":{"question":[{"id":1}]}}}"#
                                        }
                                    }
                                })
                                .to_string()
                                .into(),
                            ))
                            .await;
                    }
                    "session.end" => {
                        let _ = ws
                            .send(Message::Text(
                                json!({ "type": "success", "id": id, "result": {} })
                                    .to_string()
                                    .into(),
                            ))
                            .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let (ws_client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}"))
            .await
            .unwrap();
        let (state_tx, _state_rx) = mpsc::channel(16);
        let (payload_tx, mut payload_rx) = mpsc::channel(4);
        let (popup_tx, popup_rx) = watch::channel(Some(BrowserPopupState::default()));
        let cancel = CancellationToken::new();
        let logs = RedactedLogStore::new(50);
        let cfg = CaptureConfig {
            browser_preference: "firefox".into(),
            custom_browser_path: None,
            profile_dir: std::env::temp_dir(),
            target_url: "https://ioe.vn/trang-chu".into(),
            allowed_domains: vec!["ioe.vn".into(), "api-edu.go.vn".into()],
            max_payload_bytes: 1024 * 1024,
            popup_enabled: true,
        };

        let cancel_clone = cancel.clone();
        let handle = tokio::spawn(async move {
            let _ = drive_bidi_ws(
                ws_client,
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
            .expect("should receive Firefox BiDi payload")
            .expect("payload present");
        assert_eq!(
            payload.source_url.as_deref(),
            Some("https://api-edu.go.vn/ioe-service/v2/game/getinfo")
        );
        let parsed: Value = serde_json::from_slice(&payload.raw_bytes).unwrap();
        assert_eq!(parsed["code"], 0);

        let _ = popup_tx.send(Some(BrowserPopupState {
            exam_key: "ff-exam-1".into(),
            status: "ready".into(),
            title: "Firefox Exam".into(),
            subtitle: "1/1 hợp lệ".into(),
            shared_passage: String::new(),
            progress_pct: 100,
            items: vec![BrowserPopupItem {
                question_id: "q-1".into(),
                index: 1,
                prompt: "Hello ...".into(),
                answer: "A. world".into(),
                note: "greeting".into(),
                valid: true,
                ..Default::default()
            }],
        }));

        tokio::time::sleep(Duration::from_millis(80)).await;
        cancel.cancel();
        let _ = handle.await;
        let _ = tokio::time::timeout(Duration::from_secs(2), server_handle).await;

        let mut saw_preload = false;
        let mut saw_popup_answer = false;
        let mut saw_disown_non_target = false;
        let mut saw_session_end = false;
        while let Ok(cmd) = seen_rx.try_recv() {
            if cmd.contains("script.addPreloadScript") {
                saw_preload = true;
            }
            if cmd.contains("script.evaluate") && cmd.contains("A. world") {
                saw_popup_answer = true;
            }
            if cmd.contains("network.disownData") && cmd.contains("req-opt") {
                saw_disown_non_target = true;
            }
            if cmd.contains("session.end") {
                saw_session_end = true;
            }
        }
        assert!(saw_preload);
        assert!(saw_popup_answer);
        assert!(saw_disown_non_target);
        assert!(saw_session_end);
    }
}
