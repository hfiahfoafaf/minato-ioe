pub mod adapters;
pub mod media;
pub mod template;

use std::sync::Arc;

use genio_domain::{
    GenioError, ProviderKind, ProviderProfile, ProviderProgress, ProviderRequest, ProviderResponse,
    ProviderTestResult,
};
use genio_secrets::SecretStore;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub use adapters::{
    AiProvider, ResolvedProviderProfile, StandardHttpProvider, build_http_client,
    extract_provider_response, validate_header_pair, validate_profile,
};
pub use media::{
    MediaFetchCache, encode_base64, fetch_batch_media_attachments, is_safe_public_media_url,
};
pub use template::{
    ALLOWED_PLACEHOLDERS, TemplateContext, extract_json_path, render_safe_json_template,
};

pub struct ProviderRouter {
    gemini: StandardHttpProvider,
    openai: StandardHttpProvider,
    custom: StandardHttpProvider,
}

impl ProviderRouter {
    pub fn new(connect_timeout_secs: u64, total_timeout_secs: u64) -> Result<Self, GenioError> {
        let client = build_http_client(connect_timeout_secs, total_timeout_secs)?;
        Ok(Self {
            gemini: StandardHttpProvider::new(ProviderKind::GeminiNative, client.clone()),
            openai: StandardHttpProvider::new(ProviderKind::OpenAiCompatible, client.clone()),
            custom: StandardHttpProvider::new(ProviderKind::CustomRest, client),
        })
    }

    pub fn provider_for(&self, kind: ProviderKind) -> &dyn AiProvider {
        match kind {
            ProviderKind::GeminiNative => &self.gemini,
            ProviderKind::OpenAiCompatible => &self.openai,
            ProviderKind::CustomRest => &self.custom,
        }
    }

    pub async fn resolve_profile_async(
        &self,
        profile: &ProviderProfile,
        secrets: &Arc<dyn SecretStore>,
    ) -> Result<ResolvedProviderProfile, GenioError> {
        let secret = if profile.auth_mode == genio_domain::AuthMode::None {
            None
        } else if let Some(sref) = profile.secret_ref.clone() {
            let store = secrets.clone();
            let fetched = tokio::task::spawn_blocking(move || store.get(&sref))
                .await
                .map_err(|e| GenioError::Secret {
                    code: "VAULT_TASK_JOIN_FAILED".to_string(),
                    user_message: "Không thể truy cập dịch vụ lưu khóa bảo mật.".to_string(),
                    technical_detail: e.to_string(),
                })?;
            match fetched {
                Ok(sec) => Some(sec),
                Err(genio_secrets::SecretError::NotFound(_)) => None,
                Err(e) if e.is_unavailable() => {
                    return Err(GenioError::Secret {
                        code: "SECRETS_UNAVAILABLE".to_string(),
                        user_message:
                            "Kho lưu khóa bảo mật đang bị khóa hoặc không khả dụng. Hãy mở khóa keyring rồi thử lại."
                                .to_string(),
                        technical_detail: e.to_string(),
                    });
                }
                Err(_) => None,
            }
        } else {
            None
        };
        Ok(ResolvedProviderProfile {
            profile: profile.clone(),
            secret,
        })
    }

    pub async fn test_connection(
        &self,
        profile: &ProviderProfile,
        secrets: &Arc<dyn SecretStore>,
        cancel: CancellationToken,
    ) -> Result<ProviderTestResult, GenioError> {
        let resolved = self.resolve_profile_async(profile, secrets).await?;
        self.provider_for(profile.kind)
            .test_connection(&resolved, cancel)
            .await
    }

    pub async fn generate(
        &self,
        profile: &ProviderProfile,
        secrets: &Arc<dyn SecretStore>,
        request: ProviderRequest,
        cancel: CancellationToken,
        progress: mpsc::Sender<ProviderProgress>,
    ) -> Result<ProviderResponse, GenioError> {
        let resolved = self.resolve_profile_async(profile, secrets).await?;
        self.provider_for(profile.kind)
            .generate(&resolved, request, cancel, progress)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genio_domain::{AuthMode, StreamFormat};
    use genio_secrets::{InMemorySecretStore, SecretString};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_http<F>(handler: F) -> String
    where
        F: Fn(String, usize) -> (u16, String, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let counter = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let c = counter.clone();
                let h = handler.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let idx = c.fetch_add(1, Ordering::SeqCst);
                    let (code, extra_headers, body) = h(req, idx);
                    let status_text = match code {
                        200 => "OK",
                        302 => "Found",
                        401 => "Unauthorized",
                        404 => "Not Found",
                        429 => "Too Many Requests",
                        500 => "Internal Server Error",
                        _ => "Error",
                    };
                    let resp = format!(
                        "HTTP/1.1 {code} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        format!("http://{addr}")
    }

    #[tokio::test]
    async fn openai_and_gemini_and_custom_mock_roundtrips() {
        let base = spawn_mock_http(|req, _| {
            if req.contains("generateContent") {
                (
                    200,
                    String::new(),
                    r#"{"candidates":[{"content":{"parts":[{"text":"{\"schema_version\":1,\"items\":[]}"}]}}]}"#.to_string(),
                )
            } else if req.contains("chat/completions") {
                (
                    200,
                    String::new(),
                    r#"{"choices":[{"message":{"content":"OK_OPENAI"}}]}"#.to_string(),
                )
            } else {
                (
                    200,
                    String::new(),
                    r#"{"data":{"result":{"text":"OK_CUSTOM"}}}"#.to_string(),
                )
            }
        })
        .await;

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets
            .set("ref/test", SecretString::new("fake-secret-token"))
            .unwrap();
        let router = ProviderRouter::new(5, 10).unwrap();
        let (tx, _rx) = mpsc::channel(8);

        // Gemini
        let gem = ProviderProfile {
            id: "g".into(),
            kind: ProviderKind::GeminiNative,
            base_url: base.clone(),
            allow_insecure_http: true,
            secret_ref: Some("ref/test".into()),
            ..Default::default()
        };
        let res_g = router
            .generate(
                &gem,
                &secrets,
                ProviderRequest {
                    system_prompt: "sys".into(),
                    user_prompt: "usr".into(),
                    questions_json: "[]".into(),
                    expect_json: true,
                    response_schema_json: None,
                    ..Default::default()
                },
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap();
        assert!(res_g.text.contains("schema_version"));

        // OpenAI-compatible
        let oai = ProviderProfile {
            id: "o".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: format!("{base}/v1"),
            path: "/chat/completions".into(),
            model: "gpt-test".into(),
            auth_mode: AuthMode::Bearer,
            allow_insecure_http: true,
            secret_ref: Some("ref/test".into()),
            ..Default::default()
        };
        let res_o = router
            .generate(
                &oai,
                &secrets,
                ProviderRequest {
                    system_prompt: "sys".into(),
                    user_prompt: "usr".into(),
                    questions_json: "[]".into(),
                    expect_json: false,
                    response_schema_json: None,
                    ..Default::default()
                },
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(res_o.text, "OK_OPENAI");

        // Custom REST
        let cust = ProviderProfile {
            id: "c".into(),
            kind: ProviderKind::CustomRest,
            base_url: base,
            path: "/custom".into(),
            model: "custom-1".into(),
            auth_mode: AuthMode::XApiKey,
            body_template: Some(r#"{"m":"{{model}}","u":"{{user_prompt}}"}"#.into()),
            response_extractor_path: Some("data.result.text".into()),
            allow_insecure_http: true,
            secret_ref: Some("ref/test".into()),
            ..Default::default()
        };
        let res_c = router
            .generate(
                &cust,
                &secrets,
                ProviderRequest {
                    system_prompt: "sys".into(),
                    user_prompt: "hello".into(),
                    questions_json: "[]".into(),
                    expect_json: false,
                    response_schema_json: None,
                    ..Default::default()
                },
                CancellationToken::new(),
                tx,
            )
            .await
            .unwrap();
        assert_eq!(res_c.text, "OK_CUSTOM");
    }

    #[tokio::test]
    async fn retries_500_then_succeeds_and_does_not_retry_401() {
        let base = spawn_mock_http(|req, idx| {
            if req.contains("/auth-fail") {
                (401, String::new(), r#"{"error":"unauthorized"}"#.into())
            } else if idx == 0 {
                (500, String::new(), r#"{"error":"temporary"}"#.into())
            } else {
                (
                    200,
                    String::new(),
                    r#"{"choices":[{"message":{"content":"RECOVERED"}}]}"#.into(),
                )
            }
        })
        .await;

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets.set("ref/k", SecretString::new("secret-1")).unwrap();
        let router = ProviderRouter::new(5, 10).unwrap();
        let (tx, _rx) = mpsc::channel(8);

        let prof = ProviderProfile {
            id: "p".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: base.clone(),
            path: "/chat/completions".into(),
            model: "m".into(),
            auth_mode: AuthMode::Bearer,
            allow_insecure_http: true,
            max_retries: 2,
            secret_ref: Some("ref/k".into()),
            ..Default::default()
        };
        let ok = router
            .generate(
                &prof,
                &secrets,
                ProviderRequest {
                    system_prompt: "s".into(),
                    user_prompt: "u".into(),
                    questions_json: "[]".into(),
                    expect_json: false,
                    response_schema_json: None,
                    ..Default::default()
                },
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(ok.text, "RECOVERED");

        let auth_fail = ProviderProfile {
            path: "/auth-fail".into(),
            ..prof
        };
        let err = router
            .generate(
                &auth_fail,
                &secrets,
                ProviderRequest {
                    system_prompt: "s".into(),
                    user_prompt: "u".into(),
                    questions_json: "[]".into(),
                    expect_json: false,
                    response_schema_json: None,
                    ..Default::default()
                },
                CancellationToken::new(),
                tx,
            )
            .await
            .unwrap_err();
        assert_eq!(err.details().code, "HTTP_401");
        assert!(!err.details().retryable);
    }

    #[test]
    fn rejects_crlf_headers_and_unknown_template_placeholders() {
        assert!(validate_header_pair("X-Test", "abc\r\nEvil: 1").is_err());

        let ctx = TemplateContext {
            model: "m".into(),
            system_prompt: "s".into(),
            user_prompt: "u".into(),
            questions_json: "[]".into(),
            messages_json: serde_json::json!([]),
            max_output_tokens: 100,
            temperature: 0.2,
        };
        assert!(render_safe_json_template(r#"{"x":"{{env.SECRET}}"}"#, &ctx).is_err());
    }

    #[tokio::test]
    async fn provider_matrix_400_403_404_429_sse_oversize_redirect_and_cancel() {
        let saw_auth_on_second_origin = Arc::new(AtomicBool::new(false));
        let saw_auth_clone = saw_auth_on_second_origin.clone();

        let second_origin = spawn_mock_http(move |req, _| {
            if req.to_ascii_lowercase().contains("authorization") || req.contains("redirect-secret")
            {
                saw_auth_clone.store(true, Ordering::SeqCst);
            }
            (
                200,
                String::new(),
                r#"{"choices":[{"message":{"content":"SHOULD_NOT_REACH"}}]}"#.into(),
            )
        })
        .await;

        let rate_429_hits = Arc::new(AtomicUsize::new(0));
        let rate_hits_clone = rate_429_hits.clone();
        let sec_origin_clone = second_origin.clone();
        let base = spawn_mock_http(move |req, _idx| {
            if req.contains("/bad400") {
                (400, String::new(), r#"{"error":"bad"}"#.into())
            } else if req.contains("/forbid403") {
                (403, String::new(), r#"{"error":"forbidden"}"#.into())
            } else if req.contains("/missing404") {
                (404, String::new(), r#"{"error":"not found"}"#.into())
            } else if req.contains("/rate429") {
                if rate_hits_clone.fetch_add(1, Ordering::SeqCst) == 0 {
                    (429, "Retry-After: 0\r\n".into(), r#"{"error":"slow down"}"#.into())
                } else {
                    (200, String::new(), r#"{"choices":[{"message":{"content":"AFTER_429"}}]}"#.into())
                }
            } else if req.contains("/redirect-other") {
                (302, format!("Location: {sec_origin_clone}/chat/completions\r\n"), String::new())
            } else if req.contains("/invalid-json") {
                (200, String::new(), "not json at all".into())
            } else if req.contains("/empty") {
                (200, String::new(), String::new())
            } else if req.contains("/oversize") {
                (200, String::new(), "x".repeat(4096))
            } else if req.contains("/sse-ok") {
                let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo!\"}}]}\n\ndata: [DONE]\n";
                (200, String::new(), sse.into())
            } else if req.contains("/sse-broken") {
                let sse = "data: {broken_json\n\n";
                (200, String::new(), sse.into())
            } else {
                (200, String::new(), r#"{"choices":[{"message":{"content":"OK"}}]}"#.into())
            }
        })
        .await;

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets
            .set("ref/m", SecretString::new("redirect-secret"))
            .unwrap();
        let router = ProviderRouter::new(3, 5).unwrap();
        let (tx, _rx) = mpsc::channel(8);

        let make_prof = |path: &str| ProviderProfile {
            id: "p".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: base.clone(),
            path: path.into(),
            model: "m".into(),
            auth_mode: AuthMode::Bearer,
            allow_insecure_http: true,
            max_retries: 2,
            secret_ref: Some("ref/m".into()),
            ..Default::default()
        };
        let dummy_req = || ProviderRequest {
            system_prompt: "s".into(),
            user_prompt: "u".into(),
            questions_json: "[]".into(),
            expect_json: false,
            response_schema_json: None,
            ..Default::default()
        };

        // 400, 403, 404 do not retry
        for (path, expected) in [
            ("/bad400", "HTTP_400"),
            ("/forbid403", "HTTP_403"),
            ("/missing404", "HTTP_404"),
        ] {
            let err = router
                .generate(
                    &make_prof(path),
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone(),
                )
                .await
                .unwrap_err();
            assert_eq!(err.details().code, expected);
            assert!(!err.details().retryable);
        }

        // 429 + Retry-After retries and succeeds
        let r429 = router
            .generate(
                &make_prof("/rate429"),
                &secrets,
                dummy_req(),
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(r429.text, "AFTER_429");

        // Cross-origin redirect blocked and second origin never sees Authorization
        let err_redir = router
            .generate(
                &make_prof("/redirect-other"),
                &secrets,
                dummy_req(),
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap_err();
        assert!(!err_redir.details().code.is_empty());
        assert!(!saw_auth_on_second_origin.load(Ordering::SeqCst));

        // Invalid JSON and empty body
        assert_eq!(
            router
                .generate(
                    &make_prof("/invalid-json"),
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone()
                )
                .await
                .unwrap_err()
                .details()
                .code,
            "INVALID_PROVIDER_JSON"
        );
        assert_eq!(
            router
                .generate(
                    &make_prof("/empty"),
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone()
                )
                .await
                .unwrap_err()
                .details()
                .code,
            "INVALID_PROVIDER_JSON"
        );

        // Oversized body
        let mut small_cap = make_prof("/oversize");
        small_cap.max_response_bytes = 512;
        assert_eq!(
            router
                .generate(
                    &small_cap,
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone()
                )
                .await
                .unwrap_err()
                .details()
                .code,
            "RESPONSE_TOO_LARGE"
        );

        // SSE streaming ok & broken
        let mut sse_prof = make_prof("/sse-ok");
        sse_prof.stream_format = StreamFormat::Sse;
        let sse_ok = router
            .generate(
                &sse_prof,
                &secrets,
                dummy_req(),
                CancellationToken::new(),
                tx.clone(),
            )
            .await
            .unwrap();
        assert_eq!(sse_ok.text, "Hello!");

        let mut sse_bad = make_prof("/sse-broken");
        sse_bad.stream_format = StreamFormat::Sse;
        assert_eq!(
            router
                .generate(
                    &sse_bad,
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone()
                )
                .await
                .unwrap_err()
                .details()
                .code,
            "INVALID_SSE_CHUNK"
        );

        // Insecure http rejected when allow_insecure_http = false
        let mut no_http = make_prof("/ok");
        no_http.allow_insecure_http = false;
        assert_eq!(
            router
                .generate(
                    &no_http,
                    &secrets,
                    dummy_req(),
                    CancellationToken::new(),
                    tx.clone()
                )
                .await
                .unwrap_err()
                .details()
                .code,
            "INSECURE_HTTP_NOT_CONFIRMED"
        );

        // Pre-cancelled token returns CANCELLED immediately
        let tok = CancellationToken::new();
        tok.cancel();
        assert_eq!(
            router
                .generate(&make_prof("/ok"), &secrets, dummy_req(), tok, tx)
                .await
                .unwrap_err()
                .details()
                .code,
            "CANCELLED"
        );
    }

    #[tokio::test]
    async fn gemini_sends_response_schema_and_falls_back_on_http_400() {
        let saw_schema_first = Arc::new(AtomicBool::new(false));
        let saw_schema_clone = saw_schema_first.clone();
        let base = spawn_mock_http(move |req, _| {
            if req.contains("responseSchema") {
                saw_schema_clone.store(true, Ordering::SeqCst);
                (
                    400,
                    String::new(),
                    r#"{"error":{"message":"responseSchema unsupported"}}"#.into(),
                )
            } else {
                (
                    200,
                    String::new(),
                    r#"{"candidates":[{"content":{"parts":[{"text":"{\"schema_version\":1,\"items\":[]}"}]}}],"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":5,"totalTokenCount":15},"modelVersion":"gemini-3.5-flash-lite"}"#.into(),
                )
            }
        })
        .await;

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets.set("ref/g", SecretString::new("secret-g")).unwrap();
        let router = ProviderRouter::new(3, 5).unwrap();
        let (tx, _rx) = mpsc::channel(8);

        let mut gem = ProviderProfile {
            id: "g-schema".into(),
            kind: ProviderKind::GeminiNative,
            base_url: base,
            allow_insecure_http: true,
            secret_ref: Some("ref/g".into()),
            stream_format: StreamFormat::Sse,
            ..Default::default()
        };
        gem.max_retries = 0;

        let res = router
            .generate(
                &gem,
                &secrets,
                ProviderRequest {
                    system_prompt: "sys".into(),
                    user_prompt: "usr".into(),
                    questions_json: "[]".into(),
                    expect_json: true,
                    response_schema_json: Some(r#"{"type":"OBJECT"}"#.into()),
                    ..Default::default()
                },
                CancellationToken::new(),
                tx,
            )
            .await
            .unwrap();
        assert!(saw_schema_first.load(Ordering::SeqCst));
        assert!(res.text.contains("schema_version"));
        assert_eq!(res.usage.and_then(|u| u.total_tokens), Some(15));
    }

    #[tokio::test]
    async fn gemini_sends_multimodal_inline_data_and_falls_back_on_http_400() {
        let saw_inline_data = Arc::new(AtomicBool::new(false));
        let saw_inline_clone = saw_inline_data.clone();
        let base = spawn_mock_http(move |req, _| {
            if req.contains("inlineData") && req.contains("audio/mpeg") {
                saw_inline_clone.store(true, Ordering::SeqCst);
                (
                    400,
                    String::new(),
                    r#"{"error":{"message":"inlineData unsupported on gateway"}}"#.into(),
                )
            } else {
                (
                    200,
                    String::new(),
                    r#"{"candidates":[{"content":{"parts":[{"text":"{\"schema_version\":1,\"items\":[]}"}]}}]}"#.into(),
                )
            }
        })
        .await;

        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets.set("ref/m", SecretString::new("secret-m")).unwrap();
        let router = ProviderRouter::new(3, 5).unwrap();
        let (tx, _rx) = mpsc::channel(8);

        let mut gem = ProviderProfile {
            id: "g-mm".into(),
            kind: ProviderKind::GeminiNative,
            base_url: base,
            allow_insecure_http: true,
            secret_ref: Some("ref/m".into()),
            ..Default::default()
        };
        gem.max_retries = 0;

        let res = router
            .generate(
                &gem,
                &secrets,
                ProviderRequest {
                    system_prompt: "sys".into(),
                    user_prompt: "usr".into(),
                    questions_json: "[]".into(),
                    expect_json: true,
                    response_schema_json: None,
                    media_attachments: vec![genio_domain::InlineMediaAttachment {
                        label: "Attached audio for question_id=1:".into(),
                        mime_type: "audio/mpeg".into(),
                        base64_data: encode_base64(b"ID3test"),
                    }],
                },
                CancellationToken::new(),
                tx,
            )
            .await
            .unwrap();
        assert!(saw_inline_data.load(Ordering::SeqCst));
        assert!(res.text.contains("schema_version"));
    }
}
