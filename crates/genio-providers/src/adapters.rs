use std::time::{Duration, Instant};

use async_trait::async_trait;
use genio_domain::{
    AuthMode, GenioError, HttpMethodKind, ProviderCapabilities, ProviderKind, ProviderProfile,
    ProviderProgress, ProviderRequest, ProviderResponse, ProviderTestResult, StreamFormat,
    TokenUsage,
};
use genio_secrets::SecretString;
use genio_telemetry::redact_text;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, StatusCode, redirect};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::template::{TemplateContext, extract_json_path, render_safe_json_template};

pub struct ResolvedProviderProfile {
    pub profile: ProviderProfile,
    pub secret: Option<SecretString>,
}

#[async_trait]
pub trait AiProvider: Send + Sync {
    fn id(&self) -> ProviderKind;
    fn capabilities(&self) -> ProviderCapabilities;

    async fn test_connection(
        &self,
        resolved: &ResolvedProviderProfile,
        cancel: CancellationToken,
    ) -> Result<ProviderTestResult, GenioError>;

    async fn generate(
        &self,
        resolved: &ResolvedProviderProfile,
        request: ProviderRequest,
        cancel: CancellationToken,
        progress: mpsc::Sender<ProviderProgress>,
    ) -> Result<ProviderResponse, GenioError>;
}

pub fn validate_profile(profile: &ProviderProfile) -> Result<(), GenioError> {
    if profile.name.trim().is_empty() {
        return Err(GenioError::Validation {
            code: "EMPTY_PROFILE_NAME".to_string(),
            user_message: "Tên profile không được để trống.".to_string(),
            technical_detail: "profile.name is empty".to_string(),
        });
    }
    if profile.model.trim().is_empty() && profile.kind != ProviderKind::CustomRest {
        return Err(GenioError::Validation {
            code: "EMPTY_MODEL_ID".to_string(),
            user_message: "Model ID không được để trống.".to_string(),
            technical_detail: "profile.model is empty".to_string(),
        });
    }

    let url_str = profile.preview_final_url();
    let parsed = Url::parse(&url_str).map_err(|e| GenioError::Validation {
        code: "INVALID_URL".to_string(),
        user_message: format!("Endpoint URL không hợp lệ: {url_str}"),
        technical_detail: e.to_string(),
    })?;

    match parsed.scheme() {
        "https" => {}
        "http" => {
            if !profile.allow_insecure_http {
                return Err(GenioError::Validation {
                    code: "INSECURE_HTTP_NOT_CONFIRMED".to_string(),
                    user_message: "Endpoint dùng HTTP không mã hóa. Hãy bật xác nhận cho phép HTTP nếu đây là gateway nội bộ.".to_string(),
                    technical_detail: format!("http scheme without allow_insecure_http: {url_str}"),
                });
            }
        }
        other => {
            return Err(GenioError::Validation {
                code: "UNSUPPORTED_URL_SCHEME".to_string(),
                user_message: format!("Chỉ hỗ trợ HTTP/HTTPS, không hỗ trợ scheme `{other}`."),
                technical_detail: format!("scheme={other}"),
            });
        }
    }

    for (k, v) in &profile.extra_headers {
        validate_header_pair(k, v)?;
    }
    if let Some(ref custom_h) = profile.custom_header_name
        && profile.auth_mode == AuthMode::CustomHeader
    {
        validate_header_pair(custom_h, "placeholder")?;
    }

    Ok(())
}

pub fn validate_header_pair(name: &str, value: &str) -> Result<(), GenioError> {
    if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
        return Err(GenioError::Validation {
            code: "HEADER_CRLF_INJECTION".to_string(),
            user_message: "Tên hoặc giá trị header không được chứa ký tự xuống dòng (CR/LF)."
                .to_string(),
            technical_detail: "CRLF detected in header".to_string(),
        });
    }
    HeaderName::from_bytes(name.trim().as_bytes()).map_err(|e| GenioError::Validation {
        code: "INVALID_HEADER_NAME".to_string(),
        user_message: format!("Tên header không hợp lệ: {name}"),
        technical_detail: e.to_string(),
    })?;
    HeaderValue::from_str(value).map_err(|e| GenioError::Validation {
        code: "INVALID_HEADER_VALUE".to_string(),
        user_message: format!("Giá trị header `{name}` chứa ký tự không hợp lệ."),
        technical_detail: e.to_string(),
    })?;
    Ok(())
}

pub fn build_http_client(
    connect_timeout_secs: u64,
    total_timeout_secs: u64,
) -> Result<Client, GenioError> {
    // Block cross-origin redirects to prevent credential/Authorization leakage.
    let redirect_policy = redirect::Policy::custom(|attempt| {
        if let Some(prev) = attempt.previous().last()
            && (prev.scheme() != attempt.url().scheme()
                || prev.host_str() != attempt.url().host_str()
                || prev.port_or_known_default() != attempt.url().port_or_known_default())
        {
            return attempt.error("Cross-origin redirect blocked to protect credentials");
        }
        if attempt.previous().len() >= 3 {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });

    Client::builder()
        .connect_timeout(Duration::from_secs(connect_timeout_secs.max(1)))
        .timeout(Duration::from_secs(total_timeout_secs.max(2)))
        .redirect(redirect_policy)
        .build()
        .map_err(|e| GenioError::Provider {
            code: "HTTP_CLIENT_BUILD".to_string(),
            user_message: "Không thể khởi tạo HTTP client.".to_string(),
            technical_detail: e.to_string(),
            retryable: false,
        })
}

pub struct StandardHttpProvider {
    pub kind: ProviderKind,
    client: Client,
}

impl StandardHttpProvider {
    pub fn new(kind: ProviderKind, client: Client) -> Self {
        Self { kind, client }
    }

    fn build_request_parts(
        &self,
        resolved: &ResolvedProviderProfile,
        req: &ProviderRequest,
    ) -> Result<(Method, Url, HeaderMap, Option<Value>), GenioError> {
        let p = &resolved.profile;
        validate_profile(p)?;

        let mut final_url = p.preview_final_url();
        if p.kind == ProviderKind::GeminiNative
            && p.stream_format == StreamFormat::Sse
            && final_url.contains(":generateContent")
        {
            final_url = final_url.replace(":generateContent", ":streamGenerateContent");
        }
        let mut url = Url::parse(&final_url).map_err(|e| GenioError::Validation {
            code: "INVALID_URL".to_string(),
            user_message: "URL không hợp lệ.".to_string(),
            technical_detail: e.to_string(),
        })?;
        if p.kind == ProviderKind::GeminiNative && p.stream_format == StreamFormat::Sse {
            let has_alt = url.query_pairs().any(|(k, _)| k == "alt");
            if !has_alt {
                url.query_pairs_mut().append_pair("alt", "sse");
            }
        }

        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_str(&p.content_type)
                .unwrap_or_else(|_| HeaderValue::from_static("application/json")),
        );

        for (k, v) in &p.extra_headers {
            validate_header_pair(k, v)?;
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.insert(hn, hv);
            }
        }

        if p.auth_mode != AuthMode::None {
            let secret = resolved
                .secret
                .as_ref()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| GenioError::Secret {
                    code: "MISSING_API_KEY".to_string(),
                    user_message: "Profile đang chọn chưa có API key trong kho lưu khóa bảo mật."
                        .to_string(),
                    technical_detail: format!("profile_id={}", p.id),
                })?;

            match p.auth_mode {
                AuthMode::None => {}
                AuthMode::Bearer => {
                    let hv = HeaderValue::from_str(&format!("Bearer {}", secret.expose()))
                        .map_err(|e| GenioError::Validation {
                            code: "INVALID_SECRET_HEADER".to_string(),
                            user_message: "API key chứa ký tự không hợp lệ cho HTTP header."
                                .to_string(),
                            technical_detail: e.to_string(),
                        })?;
                    headers.insert(AUTHORIZATION, hv);
                }
                AuthMode::XApiKey => {
                    let hv = HeaderValue::from_str(secret.expose()).map_err(|e| {
                        GenioError::Validation {
                            code: "INVALID_SECRET_HEADER".to_string(),
                            user_message: "API key chứa ký tự không hợp lệ cho HTTP header."
                                .to_string(),
                            technical_detail: e.to_string(),
                        }
                    })?;
                    headers.insert(HeaderName::from_static("x-api-key"), hv);
                }
                AuthMode::GoogleApiKey => {
                    let hv = HeaderValue::from_str(secret.expose()).map_err(|e| {
                        GenioError::Validation {
                            code: "INVALID_SECRET_HEADER".to_string(),
                            user_message: "API key chứa ký tự không hợp lệ cho HTTP header."
                                .to_string(),
                            technical_detail: e.to_string(),
                        }
                    })?;
                    headers.insert(HeaderName::from_static("x-goog-api-key"), hv);
                }
                AuthMode::CustomHeader => {
                    let hname = p
                        .custom_header_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| GenioError::Validation {
                            code: "MISSING_CUSTOM_HEADER_NAME".to_string(),
                            user_message: "Chưa nhập tên Custom Header.".to_string(),
                            technical_detail: "custom_header_name empty".to_string(),
                        })?;
                    validate_header_pair(hname, secret.expose())?;
                    let hn = HeaderName::from_bytes(hname.as_bytes()).unwrap();
                    let hv = HeaderValue::from_str(secret.expose()).unwrap();
                    headers.insert(hn, hv);
                }
                AuthMode::QueryParam => {
                    let qname = p
                        .query_param_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("key");
                    url.query_pairs_mut().append_pair(qname, secret.expose());
                }
            }
        }

        let method = match p.method {
            HttpMethodKind::Get => Method::GET,
            HttpMethodKind::Post => Method::POST,
            HttpMethodKind::Put => Method::PUT,
            HttpMethodKind::Patch => Method::PATCH,
        };

        let body = if method == Method::GET {
            None
        } else {
            Some(build_provider_body(p, req)?)
        };

        Ok((method, url, headers, body))
    }

    async fn execute_with_retry(
        &self,
        resolved: &ResolvedProviderProfile,
        req: &ProviderRequest,
        cancel: &CancellationToken,
        progress: Option<&mpsc::Sender<ProviderProgress>>,
    ) -> Result<(u16, u64, Vec<u8>), GenioError> {
        let p = &resolved.profile;
        let max_attempts = p.max_retries.saturating_add(1);
        let mut attempt = 0u32;
        let mut active_req = req.clone();
        let mut retried_without_schema = false;
        let mut retried_without_media = false;

        loop {
            attempt += 1;
            let (method, url, headers, body) = self.build_request_parts(resolved, &active_req)?;

            let start = Instant::now();
            let mut builder = self
                .client
                .request(method, url)
                .headers(headers)
                .timeout(Duration::from_secs(p.total_timeout_seconds.max(1)));
            if let Some(json_body) = body {
                builder = builder.json(&json_body);
            }

            let resp_fut = builder.send();
            let resp = tokio::select! {
                _ = cancel.cancelled() => {
                    return Err(GenioError::Provider {
                        code: "CANCELLED".to_string(),
                        user_message: "Yêu cầu đã bị hủy.".to_string(),
                        technical_detail: "cancelled by user".to_string(),
                        retryable: false,
                    });
                }
                r = resp_fut => r,
            };

            let resp = match resp {
                Ok(r) => r,
                Err(e) => {
                    let is_timeout = e.is_timeout() || e.is_connect();
                    let detail = redact_text(&e.to_string());
                    if is_timeout && attempt < max_attempts {
                        sleep_backoff(attempt, None, cancel).await?;
                        continue;
                    }
                    let (code, msg) = if e.is_timeout() {
                        (
                            "HTTP_TIMEOUT",
                            "Kết nối đến provider bị quá thời gian (timeout).",
                        )
                    } else if e.is_connect() {
                        (
                            "HTTP_CONNECT",
                            "Không thể kết nối đến endpoint provider (DNS/TLS/TCP).",
                        )
                    } else {
                        ("HTTP_REQUEST_FAILED", "Lỗi khi gửi yêu cầu đến provider.")
                    };
                    return Err(GenioError::Provider {
                        code: code.to_string(),
                        user_message: msg.to_string(),
                        technical_detail: detail,
                        retryable: is_timeout,
                    });
                }
            };

            let status = resp.status();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());

            let bytes = read_bounded_body(resp, p, p.max_response_bytes, cancel, progress).await?;
            let duration_ms = start.elapsed().as_millis() as u64;

            if status.is_success() {
                return Ok((status.as_u16(), duration_ms, bytes));
            }

            // If a Gemini gateway/model rejects `inlineData` attachments with HTTP 400,
            // transparently retry once as text-only so solving still completes cleanly.
            if status == StatusCode::BAD_REQUEST
                && p.kind == ProviderKind::GeminiNative
                && !active_req.media_attachments.is_empty()
                && !retried_without_media
            {
                retried_without_media = true;
                active_req.media_attachments.clear();
                attempt = attempt.saturating_sub(1);
                continue;
            }

            // If a Gemini gateway/model rejects `responseSchema` with HTTP 400,
            // transparently retry once keeping `responseMimeType: application/json`.
            if status == StatusCode::BAD_REQUEST
                && p.kind == ProviderKind::GeminiNative
                && active_req.response_schema_json.is_some()
                && !retried_without_schema
            {
                retried_without_schema = true;
                active_req.response_schema_json = None;
                attempt = attempt.saturating_sub(1);
                continue;
            }

            let retryable = matches!(
                status,
                StatusCode::REQUEST_TIMEOUT
                    | StatusCode::TOO_MANY_REQUESTS
                    | StatusCode::INTERNAL_SERVER_ERROR
                    | StatusCode::BAD_GATEWAY
                    | StatusCode::SERVICE_UNAVAILABLE
                    | StatusCode::GATEWAY_TIMEOUT
            );

            if retryable && attempt < max_attempts {
                sleep_backoff(attempt, retry_after, cancel).await?;
                continue;
            }

            let preview = redact_text(&String::from_utf8_lossy(&bytes[..bytes.len().min(400)]));
            let (code, user_msg) = classify_http_status(status);
            return Err(GenioError::Provider {
                code: code.to_string(),
                user_message: user_msg.to_string(),
                technical_detail: format!("HTTP {}: {}", status.as_u16(), preview),
                retryable,
            });
        }
    }
}

#[async_trait]
impl AiProvider for StandardHttpProvider {
    fn id(&self) -> ProviderKind {
        self.kind
    }

    fn capabilities(&self) -> ProviderCapabilities {
        match self.kind {
            ProviderKind::GeminiNative => ProviderCapabilities {
                streaming: true,
                json_mode: true,
                json_schema: true,
                model_listing: false,
                usage_reporting: true,
                image_input: true,
                cancellation: true,
            },
            ProviderKind::OpenAiCompatible => ProviderCapabilities {
                streaming: true,
                json_mode: true,
                json_schema: false,
                model_listing: false,
                usage_reporting: true,
                image_input: false,
                cancellation: true,
            },
            ProviderKind::CustomRest => ProviderCapabilities {
                streaming: true,
                json_mode: false,
                json_schema: false,
                model_listing: false,
                usage_reporting: false,
                image_input: false,
                cancellation: true,
            },
        }
    }

    async fn test_connection(
        &self,
        resolved: &ResolvedProviderProfile,
        cancel: CancellationToken,
    ) -> Result<ProviderTestResult, GenioError> {
        let ping_req = ProviderRequest {
            system_prompt: "Connection check. Reply briefly with OK.".to_string(),
            user_prompt: "Reply OK".to_string(),
            questions_json: "[]".to_string(),
            expect_json: false,
            response_schema_json: None,
            media_attachments: Vec::new(),
        };

        let started = Instant::now();
        match self
            .execute_with_retry(resolved, &ping_req, &cancel, None)
            .await
        {
            Ok((status_code, duration_ms, bytes)) => {
                let preview = redact_text(&String::from_utf8_lossy(&bytes[..bytes.len().min(300)]));
                let parsed_ok = extract_provider_response(&resolved.profile, &bytes).is_ok();
                Ok(ProviderTestResult {
                    ok: parsed_ok,
                    status_code: Some(status_code),
                    duration_ms,
                    category: if parsed_ok {
                        "OK".to_string()
                    } else {
                        "Unsupported Response".to_string()
                    },
                    safe_message: if parsed_ok {
                        format!("Kết nối thành công (HTTP {status_code}, {duration_ms} ms).")
                    } else {
                        "Endpoint trả HTTP 200 nhưng không khớp đường dẫn trích xuất nội dung."
                            .to_string()
                    },
                    redacted_preview: Some(preview),
                })
            }
            Err(err) => {
                let details = err.details();
                Ok(ProviderTestResult {
                    ok: false,
                    status_code: None,
                    duration_ms: started.elapsed().as_millis() as u64,
                    category: details.code,
                    safe_message: details.user_message,
                    redacted_preview: Some(redact_text(&details.technical_detail)),
                })
            }
        }
    }

    async fn generate(
        &self,
        resolved: &ResolvedProviderProfile,
        request: ProviderRequest,
        cancel: CancellationToken,
        progress: mpsc::Sender<ProviderProgress>,
    ) -> Result<ProviderResponse, GenioError> {
        let (status_code, duration_ms, bytes) = self
            .execute_with_retry(resolved, &request, &cancel, Some(&progress))
            .await?;

        let (text, usage, model_reported) = extract_provider_response(&resolved.profile, &bytes)?;
        Ok(ProviderResponse {
            text,
            status_code,
            duration_ms,
            usage,
            model_reported,
        })
    }
}

fn build_provider_body(p: &ProviderProfile, req: &ProviderRequest) -> Result<Value, GenioError> {
    match p.kind {
        ProviderKind::GeminiNative => {
            let mut gen_cfg = serde_json::Map::new();
            if let Some(t) = p.temperature {
                gen_cfg.insert("temperature".into(), json!(t));
            } else if req.expect_json {
                gen_cfg.insert("temperature".into(), json!(0.1));
            }
            if let Some(max_tok) = p.max_output_tokens {
                gen_cfg.insert("maxOutputTokens".into(), json!(max_tok));
            }
            if req.expect_json {
                gen_cfg.insert("responseMimeType".into(), json!("application/json"));
                if let Some(ref schema_str) = req.response_schema_json
                    && let Ok(schema_val) = serde_json::from_str::<Value>(schema_str)
                {
                    gen_cfg.insert("responseSchema".into(), schema_val);
                }
                let m = p.model.to_ascii_lowercase();
                if m.contains("2.5") && !m.contains("pro") {
                    gen_cfg.insert("thinkingConfig".into(), json!({ "thinkingBudget": 0 }));
                }
            }
            let mut user_parts = Vec::with_capacity(1 + req.media_attachments.len() * 2);
            user_parts.push(json!({ "text": req.user_prompt }));
            for att in &req.media_attachments {
                user_parts.push(json!({ "text": att.label }));
                user_parts.push(json!({
                    "inlineData": {
                        "mimeType": att.mime_type,
                        "data": att.base64_data
                    }
                }));
            }
            Ok(json!({
                "systemInstruction": {
                    "parts": [{ "text": req.system_prompt }]
                },
                "contents": [{
                    "role": "user",
                    "parts": user_parts
                }],
                "generationConfig": gen_cfg
            }))
        }
        ProviderKind::OpenAiCompatible => {
            let mut body = serde_json::Map::new();
            body.insert("model".into(), json!(p.model));
            body.insert(
                "messages".into(),
                json!([
                    { "role": "system", "content": req.system_prompt },
                    { "role": "user", "content": req.user_prompt }
                ]),
            );
            if let Some(t) = p.temperature {
                body.insert("temperature".into(), json!(t));
            }
            if let Some(max_tok) = p.max_output_tokens {
                body.insert("max_tokens".into(), json!(max_tok));
            }
            if req.expect_json {
                body.insert("response_format".into(), json!({ "type": "json_object" }));
            }
            if p.stream_format == StreamFormat::Sse {
                body.insert("stream".into(), json!(true));
            }
            Ok(Value::Object(body))
        }
        ProviderKind::CustomRest => {
            let tpl = p.body_template.as_deref().unwrap_or(
                r#"{"model":"{{model}}","prompt":"{{user_prompt}}","system":"{{system_prompt}}"}"#,
            );
            let ctx = TemplateContext {
                model: p.model.clone(),
                system_prompt: req.system_prompt.clone(),
                user_prompt: req.user_prompt.clone(),
                questions_json: req.questions_json.clone(),
                messages_json: json!([
                    { "role": "system", "content": req.system_prompt },
                    { "role": "user", "content": req.user_prompt }
                ]),
                max_output_tokens: p.max_output_tokens.unwrap_or(2048),
                temperature: p.temperature.unwrap_or(0.2),
            };
            render_safe_json_template(tpl, &ctx)
        }
    }
}

pub fn extract_provider_response(
    p: &ProviderProfile,
    bytes: &[u8],
) -> Result<(String, Option<TokenUsage>, Option<String>), GenioError> {
    if p.stream_format == StreamFormat::Sse {
        return extract_sse_response(p, bytes);
    }
    if p.stream_format == StreamFormat::Ndjson {
        return extract_ndjson_response(p, bytes);
    }

    let val: Value = serde_json::from_slice(bytes).map_err(|e| GenioError::Provider {
        code: "INVALID_PROVIDER_JSON".to_string(),
        user_message: "Provider trả về dữ liệu không phải JSON hợp lệ.".to_string(),
        technical_detail: redact_text(&e.to_string()),
        retryable: false,
    })?;

    extract_single_json_value(p, &val)
}

fn extract_sse_response(
    p: &ProviderProfile,
    bytes: &[u8],
) -> Result<(String, Option<TokenUsage>, Option<String>), GenioError> {
    let raw = std::str::from_utf8(bytes).map_err(|e| GenioError::Provider {
        code: "INVALID_SSE_UTF8".to_string(),
        user_message: "Luồng SSE không phải UTF-8 hợp lệ.".to_string(),
        technical_detail: e.to_string(),
        retryable: false,
    })?;

    let mut out = String::new();
    let mut last_usage = None;
    let mut last_model = None;
    let mut saw_done = false;
    let mut saw_data_line = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
            continue;
        }
        let Some(payload) = trimmed.strip_prefix("data:") else {
            continue;
        };
        saw_data_line = true;
        let payload = payload.trim();
        if payload == "[DONE]" {
            saw_done = true;
            break;
        }
        let val: Value = serde_json::from_str(payload).map_err(|e| GenioError::Provider {
            code: "INVALID_SSE_CHUNK".to_string(),
            user_message: "Luồng SSE chứa JSON chunk bị hỏng.".to_string(),
            technical_detail: redact_text(&e.to_string()),
            retryable: false,
        })?;

        if let Some(chunk_text) = extract_stream_delta_text(p, &val) {
            out.push_str(&chunk_text);
        }
        if let Some(u) = extract_usage(&val).or_else(|| extract_gemini_usage(&val)) {
            last_usage = Some(u);
        }
        if let Some(m) = val
            .get("model")
            .or_else(|| val.get("modelVersion"))
            .and_then(Value::as_str)
        {
            last_model = Some(m.to_string());
        }
    }

    // Fallback: if an endpoint ignored SSE negotiation and returned a single JSON payload.
    if !saw_data_line
        && raw.trim_start().starts_with('{')
        && let Ok(val) = serde_json::from_slice::<Value>(bytes)
        && let Ok(single) = extract_single_json_value(p, &val)
    {
        return Ok(single);
    }

    if out.is_empty() && !saw_done {
        return Err(GenioError::Provider {
            code: "EMPTY_STREAM_RESPONSE".to_string(),
            user_message: "Luồng SSE kết thúc mà không có nội dung hợp lệ.".to_string(),
            technical_detail: "no SSE data chunks extracted".to_string(),
            retryable: false,
        });
    }
    if out.is_empty() {
        return Err(GenioError::Provider {
            code: "EMPTY_STREAM_RESPONSE".to_string(),
            user_message: "Provider trả về luồng SSE rỗng.".to_string(),
            technical_detail: "empty SSE output".to_string(),
            retryable: false,
        });
    }

    Ok((out, last_usage, last_model))
}

fn extract_ndjson_response(
    p: &ProviderProfile,
    bytes: &[u8],
) -> Result<(String, Option<TokenUsage>, Option<String>), GenioError> {
    let raw = std::str::from_utf8(bytes).map_err(|e| GenioError::Provider {
        code: "INVALID_NDJSON_UTF8".to_string(),
        user_message: "Luồng NDJSON không phải UTF-8 hợp lệ.".to_string(),
        technical_detail: e.to_string(),
        retryable: false,
    })?;

    let mut out = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(trimmed).map_err(|e| GenioError::Provider {
            code: "INVALID_NDJSON_LINE".to_string(),
            user_message: "Dòng NDJSON từ provider bị lỗi cú pháp.".to_string(),
            technical_detail: redact_text(&e.to_string()),
            retryable: false,
        })?;
        if let Some(chunk) = extract_stream_delta_text(p, &val) {
            out.push_str(&chunk);
        }
    }

    if out.is_empty() {
        return Err(GenioError::Provider {
            code: "EMPTY_STREAM_RESPONSE".to_string(),
            user_message: "NDJSON không chứa nội dung văn bản nào.".to_string(),
            technical_detail: "empty NDJSON output".to_string(),
            retryable: false,
        });
    }
    Ok((out, None, None))
}

fn extract_stream_delta_text(p: &ProviderProfile, val: &Value) -> Option<String> {
    if let Some(ref custom_path) = p.response_extractor_path
        && !custom_path.trim().is_empty()
    {
        return extract_json_path(val, custom_path);
    }
    match p.kind {
        ProviderKind::OpenAiCompatible => val
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta").or_else(|| c.get("message")))
            .and_then(|d| d.get("content"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        ProviderKind::GeminiNative => val
            .get("candidates")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter(|part| {
                        !part
                            .get("thought")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                    })
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty()),
        ProviderKind::CustomRest => None,
    }
}

fn extract_usage(val: &Value) -> Option<TokenUsage> {
    val.get("usage").map(|u| TokenUsage {
        input_tokens: u.get("prompt_tokens").and_then(Value::as_u64),
        output_tokens: u.get("completion_tokens").and_then(Value::as_u64),
        total_tokens: u.get("total_tokens").and_then(Value::as_u64),
    })
}

fn extract_gemini_usage(val: &Value) -> Option<TokenUsage> {
    val.get("usageMetadata").map(|u| TokenUsage {
        input_tokens: u.get("promptTokenCount").and_then(Value::as_u64),
        output_tokens: u.get("candidatesTokenCount").and_then(Value::as_u64),
        total_tokens: u.get("totalTokenCount").and_then(Value::as_u64),
    })
}

fn extract_single_json_value(
    p: &ProviderProfile,
    val: &Value,
) -> Result<(String, Option<TokenUsage>, Option<String>), GenioError> {
    if let Some(ref custom_path) = p.response_extractor_path
        && !custom_path.trim().is_empty()
    {
        let extracted =
            extract_json_path(val, custom_path).ok_or_else(|| GenioError::Provider {
                code: "EXTRACTOR_PATH_NOT_FOUND".to_string(),
                user_message: format!(
                    "Không tìm thấy dữ liệu tại đường dẫn `{custom_path}` trong response."
                ),
                technical_detail: format!("missing path {custom_path}"),
                retryable: false,
            })?;
        return Ok((extracted, None, None));
    }

    match p.kind {
        ProviderKind::GeminiNative => {
            let text = val
                .get("candidates")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(|parts| parts.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter(|p| !p.get("thought").and_then(Value::as_bool).unwrap_or(false))
                        .filter_map(|p| p.get("text").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .filter(|s| !s.is_empty())
                .ok_or_else(|| GenioError::Provider {
                    code: "GEMINI_EMPTY_CANDIDATES".to_string(),
                    user_message: "Gemini không trả về candidates/text hợp lệ.".to_string(),
                    technical_detail: "missing candidates[0].content.parts[].text".to_string(),
                    retryable: false,
                })?;

            let usage = val.get("usageMetadata").map(|u| TokenUsage {
                input_tokens: u.get("promptTokenCount").and_then(Value::as_u64),
                output_tokens: u.get("candidatesTokenCount").and_then(Value::as_u64),
                total_tokens: u.get("totalTokenCount").and_then(Value::as_u64),
            });
            let model = val
                .get("modelVersion")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            Ok((text, usage, model))
        }
        ProviderKind::OpenAiCompatible => {
            let text = val
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .ok_or_else(|| GenioError::Provider {
                    code: "OPENAI_EMPTY_CHOICES".to_string(),
                    user_message:
                        "OpenAI-compatible endpoint không trả về `choices[0].message.content`."
                            .to_string(),
                    technical_detail: "missing choices[0].message.content".to_string(),
                    retryable: false,
                })?;

            let usage = extract_usage(val);
            let model = val
                .get("model")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            Ok((text, usage, model))
        }
        ProviderKind::CustomRest => {
            // Try common paths if user left response_extractor_path blank
            for candidate in ["text", "result", "data.text", "data.result.text", "output"] {
                if let Some(s) = extract_json_path(val, candidate) {
                    return Ok((s, None, None));
                }
            }
            Err(GenioError::Provider {
                code: "CUSTOM_RESPONSE_UNMAPPED".to_string(),
                user_message: "Chưa cấu hình Response extractor path cho Custom REST.".to_string(),
                technical_detail: "missing response_extractor_path".to_string(),
                retryable: false,
            })
        }
    }
}

async fn read_bounded_body(
    mut resp: reqwest::Response,
    profile: &ProviderProfile,
    max_bytes: usize,
    cancel: &CancellationToken,
    progress: Option<&mpsc::Sender<ProviderProgress>>,
) -> Result<Vec<u8>, GenioError> {
    let mut buf = Vec::new();
    let mut line_cursor = 0usize;
    loop {
        let chunk_opt = tokio::select! {
            _ = cancel.cancelled() => {
                return Err(GenioError::Provider {
                    code: "CANCELLED".to_string(),
                    user_message: "Đã hủy khi đang nhận phản hồi.".to_string(),
                    technical_detail: "cancelled during body stream".to_string(),
                    retryable: false,
                });
            }
            c = resp.chunk() => c.map_err(|e| GenioError::Provider {
                code: "HTTP_READ_ERROR".to_string(),
                user_message: "Lỗi đọc dữ liệu phản hồi từ provider.".to_string(),
                technical_detail: redact_text(&e.to_string()),
                retryable: true,
            })?
        };
        let Some(chunk) = chunk_opt else {
            break;
        };
        if buf.len() + chunk.len() > max_bytes {
            return Err(GenioError::Provider {
                code: "RESPONSE_TOO_LARGE".to_string(),
                user_message: format!("Phản hồi từ provider vượt giới hạn {max_bytes} bytes."),
                technical_detail: format!("exceeded max_response_bytes={max_bytes}"),
                retryable: false,
            });
        }
        buf.extend_from_slice(&chunk);

        if let Some(tx) = progress {
            let mut delta_acc = String::new();
            if profile.stream_format != StreamFormat::None {
                while let Some(rel_nl) = buf[line_cursor..].iter().position(|&b| b == b'\n') {
                    let line_end = line_cursor + rel_nl;
                    if let Ok(line_str) = std::str::from_utf8(&buf[line_cursor..line_end]) {
                        let trimmed = line_str.trim();
                        let json_part = match profile.stream_format {
                            StreamFormat::Sse => trimmed.strip_prefix("data:").map(str::trim),
                            StreamFormat::Ndjson => Some(trimmed),
                            StreamFormat::None => None,
                        };
                        if let Some(jp) = json_part
                            && !jp.is_empty()
                            && jp != "[DONE]"
                            && let Ok(val) = serde_json::from_str::<Value>(jp)
                            && let Some(txt) = extract_stream_delta_text(profile, &val)
                        {
                            delta_acc.push_str(&txt);
                        }
                    }
                    line_cursor = line_end + 1;
                }
            }
            let _ = tx.try_send(ProviderProgress {
                bytes_received: buf.len(),
                message: format!("Đã nhận {} bytes...", buf.len()),
                text_delta: if delta_acc.is_empty() {
                    None
                } else {
                    Some(delta_acc)
                },
            });
        }
    }
    Ok(buf)
}

async fn sleep_backoff(
    attempt: u32,
    retry_after_secs: Option<u64>,
    cancel: &CancellationToken,
) -> Result<(), GenioError> {
    let base_ms = match attempt {
        1 => 800,
        2 => 2000,
        _ => 4000,
    };
    let jitter: u64 = rand::random_range(0..=250);
    let wait = if let Some(ra) = retry_after_secs {
        Duration::from_secs(ra.min(30))
    } else {
        Duration::from_millis(base_ms + jitter)
    };

    tokio::select! {
        _ = cancel.cancelled() => Err(GenioError::Provider {
            code: "CANCELLED".to_string(),
            user_message: "Đã hủy trong lúc chờ retry.".to_string(),
            technical_detail: "cancelled during retry sleep".to_string(),
            retryable: false,
        }),
        _ = tokio::time::sleep(wait) => Ok(()),
    }
}

fn classify_http_status(status: StatusCode) -> (&'static str, &'static str) {
    match status {
        StatusCode::BAD_REQUEST => (
            "HTTP_400",
            "Request không hợp lệ (HTTP 400). Kiểm tra cấu hình model/body.",
        ),
        StatusCode::UNAUTHORIZED => (
            "HTTP_401",
            "API key không được chấp nhận (HTTP 401). Kiểm tra lại key.",
        ),
        StatusCode::FORBIDDEN => (
            "HTTP_403",
            "Không có quyền truy cập endpoint/model (HTTP 403).",
        ),
        StatusCode::NOT_FOUND => (
            "HTTP_404",
            "Endpoint trả về 404. Kiểm tra Base URL, Path và Model ID.",
        ),
        StatusCode::TOO_MANY_REQUESTS => (
            "HTTP_429",
            "Provider đã giới hạn tốc độ (HTTP 429). Thử giảm concurrency hoặc chờ.",
        ),
        s if s.is_server_error() => ("HTTP_5XX", "Lỗi máy chủ từ phía provider (5xx)."),
        _ => ("HTTP_ERROR", "Provider trả về mã lỗi HTTP."),
    }
}
