use std::collections::BTreeSet;

use chrono::Utc;
use genio_domain::{
    CaptureSource, CapturedPayload, Choice, ContentBlock, ExamSnapshot, GenioError, MediaKind,
    MediaReference, ParseReport, ParseWarning, Question, SafeMetadata,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

pub const DEFAULT_MAX_PAYLOAD_BYTES: usize = 10 * 1024 * 1024;

const SENSITIVE_KEY_TOKENS: &[&str] = &[
    "token",
    "accesstoken",
    "refreshtoken",
    "cookie",
    "authorization",
    "apikey",
    "password",
    "secret",
    "accountid",
    "accountname",
    "fullname",
    "session",
    "email",
    "phone",
];

#[derive(Debug, Clone, Copy)]
pub struct ParserOptions {
    pub max_payload_bytes: usize,
}

impl Default for ParserOptions {
    fn default() -> Self {
        Self {
            max_payload_bytes: DEFAULT_MAX_PAYLOAD_BYTES,
        }
    }
}

pub fn is_sensitive_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    normalized == "user"
        || SENSITIVE_KEY_TOKENS
            .iter()
            .any(|marker| normalized.contains(marker))
}

/// Recursively redacts sensitive fields from arbitrary JSON values for safe preview/diagnostics.
pub fn redact_json_value(value: &Value) -> (Value, usize) {
    let mut count = 0usize;
    let redacted = redact_recursive(value, &mut count);
    (redacted, count)
}

fn redact_recursive(value: &Value, count: &mut usize) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                if is_sensitive_key(k) {
                    *count += 1;
                    out.insert(k.clone(), Value::String("[REDACTED]".to_string()));
                } else {
                    out.insert(k.clone(), redact_recursive(v, count));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(|v| redact_recursive(v, count)).collect()),
        other => other.clone(),
    }
}

/// Strips dangerous HTML elements (`<script>`, `<iframe>`, `<style>`), inline `on*=` attributes,
/// and `javascript:` / `file:` URIs from untrusted HTML fragments.
pub fn sanitize_html_fragment(raw: &str) -> String {
    let mut cleaned = strip_tag_block(raw, "script");
    cleaned = strip_tag_block(&cleaned, "iframe");
    cleaned = strip_tag_block(&cleaned, "style");
    cleaned = strip_tag_block(&cleaned, "object");
    cleaned = strip_tag_block(&cleaned, "embed");

    // Remove dangerous inline event handlers & javascript:/file: URIs case-insensitively
    let mut result = String::with_capacity(cleaned.len());
    let lower = cleaned.to_ascii_lowercase();
    let bytes = cleaned.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest_lower = &lower[i..];
        if rest_lower.starts_with("javascript:") || rest_lower.starts_with("file:") {
            let skip_len = if rest_lower.starts_with("javascript:") {
                "javascript:".len()
            } else {
                "file:".len()
            };
            result.push_str("blocked:");
            i += skip_len;
            continue;
        }
        if rest_lower.starts_with(" on") && looks_like_event_attr(&rest_lower[1..]) {
            // Skip up to next space or '>'
            let mut j = i + 1;
            let mut in_quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    in_quote = Some(b);
                } else if b == b'>' || b == b' ' {
                    break;
                }
                j += 1;
            }
            i = j;
            continue;
        }
        let ch = cleaned[i..].chars().next().unwrap_or('\0');
        result.push(ch);
        i += ch.len_utf8();
    }
    result.trim().to_string()
}

fn looks_like_event_attr(s: &str) -> bool {
    let after_on = &s[2..];
    if let Some(eq_idx) = after_on.find('=') {
        let name = &after_on[..eq_idx];
        !name.is_empty() && name.len() <= 24 && name.chars().all(|c| c.is_ascii_alphabetic())
    } else {
        false
    }
}

fn strip_tag_block(input: &str, tag: &str) -> String {
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}>");
    let mut current = input.to_string();
    loop {
        let lower = current.to_ascii_lowercase();
        let Some(start) = lower.find(&open_pat) else {
            break;
        };
        if let Some(rel_end) = lower[start..].find(&close_pat) {
            let end = start + rel_end + close_pat.len();
            current.replace_range(start..end, "");
        } else if let Some(rel_gt) = lower[start..].find('>') {
            let end = start + rel_gt + 1;
            current.replace_range(start..end, "");
        } else {
            current.truncate(start);
            break;
        }
    }
    current
}

pub fn validate_media_url(raw: &str) -> Option<MediaReference> {
    let trimmed = raw.trim();
    let normalized = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    };
    let parsed = Url::parse(&normalized).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let safe_scheme = matches!(scheme.as_str(), "http" | "https");
    let lower_path = parsed.path().to_ascii_lowercase();
    let kind = if lower_path.ends_with(".mp3")
        || lower_path.ends_with(".wav")
        || lower_path.ends_with(".ogg")
        || lower_path.ends_with(".m4a")
        || lower_path.ends_with(".aac")
        || lower_path.ends_with(".flac")
    {
        MediaKind::Audio
    } else if lower_path.ends_with(".png")
        || lower_path.ends_with(".jpg")
        || lower_path.ends_with(".jpeg")
        || lower_path.ends_with(".webp")
        || lower_path.ends_with(".gif")
    {
        MediaKind::Image
    } else if lower_path.ends_with(".mp4") || lower_path.ends_with(".webm") {
        MediaKind::Video
    } else {
        MediaKind::Other
    };
    Some(MediaReference {
        kind,
        url: if safe_scheme {
            parsed.to_string()
        } else {
            format!("[UNSAFE_SCHEME:{}]", scheme)
        },
        safe_scheme,
    })
}

pub fn parse_captured_payload(
    payload: &CapturedPayload,
    options: ParserOptions,
) -> Result<ParseReport, GenioError> {
    parse_json_bytes(
        &payload.raw_bytes,
        payload.source,
        payload.captured_at,
        options,
    )
}

pub fn parse_json_bytes(
    raw_bytes: &[u8],
    source: CaptureSource,
    captured_at: chrono::DateTime<Utc>,
    options: ParserOptions,
) -> Result<ParseReport, GenioError> {
    if raw_bytes.len() > options.max_payload_bytes {
        return Err(GenioError::Parse {
            code: "PAYLOAD_TOO_LARGE".to_string(),
            user_message: format!(
                "Payload vượt quá giới hạn kích thước ({} bytes > {} bytes).",
                raw_bytes.len(),
                options.max_payload_bytes
            ),
            technical_detail: format!("raw_bytes.len() = {}", raw_bytes.len()),
        });
    }

    let clean_bytes = raw_bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(raw_bytes);
    let root: Value = serde_json::from_slice(clean_bytes).map_err(|e| GenioError::Parse {
        code: "INVALID_JSON".to_string(),
        user_message: "Dữ liệu không phải JSON hợp lệ.".to_string(),
        technical_detail: format!("serde_json parse error: {e}"),
    })?;

    let root_obj = root.as_object().ok_or_else(|| GenioError::Parse {
        code: "ROOT_NOT_OBJECT".to_string(),
        user_message: "JSON gốc phải là một object.".to_string(),
        technical_detail: "root JSON value is not an object".to_string(),
    })?;

    let (_, redacted_fields_count) = redact_json_value(&root);

    let mut warnings = Vec::new();

    if root_obj.get("HaveError").and_then(Value::as_bool) == Some(true) {
        let msg = root_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Nguồn báo lỗi HaveError=true");
        warnings.push(ParseWarning {
            question_index: None,
            code: "SOURCE_HAVE_ERROR".to_string(),
            message: format!("Envelope nguồn báo lỗi: {msg}"),
        });
    }

    let data_obj_opt = root_obj.get("data").and_then(Value::as_object);

    let (game_obj_opt, raw_questions) = if let Some(data_obj) = data_obj_opt {
        let game_obj_opt = data_obj
            .get("game")
            .or_else(|| data_obj.get("exam"))
            .or_else(|| data_obj.get("info"))
            .and_then(Value::as_object);
        let arr = if let Some(game_obj) = game_obj_opt {
            extract_question_array(game_obj).ok_or_else(|| GenioError::Parse {
                code: "UNSUPPORTED_PAYLOAD_FORMAT".to_string(),
                user_message:
                    "Unsupported payload format: `data.game.question` không phải danh sách câu hỏi."
                        .to_string(),
                technical_detail: "missing or non-array `data.game.question`".to_string(),
            })?
        } else if let Some(arr) = extract_question_array(data_obj) {
            arr
        } else {
            return Err(GenioError::Parse {
                code: "UNSUPPORTED_PAYLOAD_FORMAT".to_string(),
                user_message:
                    "Unsupported payload format: Không tìm thấy object `data.game` trong JSON."
                        .to_string(),
                technical_detail: "missing or non-object `data.game` and no question array"
                    .to_string(),
            });
        };
        (game_obj_opt, arr)
    } else if let Some(arr) = extract_question_array(root_obj) {
        (None, arr)
    } else {
        return Err(GenioError::Parse {
            code: "UNSUPPORTED_PAYLOAD_FORMAT".to_string(),
            user_message: "Unsupported payload format: Không tìm thấy object `data` trong JSON."
                .to_string(),
            technical_detail: "missing or non-object `data`".to_string(),
        });
    };

    if raw_questions.is_empty() {
        return Err(GenioError::Parse {
            code: "EMPTY_QUESTION_LIST".to_string(),
            user_message: "Danh sách câu hỏi (`data.game.question`) đang rỗng.".to_string(),
            technical_detail: "data.game.question array length is 0".to_string(),
        });
    }

    let source_exam_id = game_obj_opt
        .and_then(|g| g.get("examKey").or_else(|| g.get("examCode")))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            data_obj_opt
                .and_then(|d| d.get("idExam"))
                .and_then(Value::as_i64)
                .filter(|&v| v > 0)
                .map(|v| v.to_string())
        });

    let title = data_obj_opt
        .and_then(|d| {
            d.get("excersiseName")
                .or_else(|| d.get("exerciseName"))
                .or_else(|| d.get("examName"))
                .or_else(|| d.get("roundName"))
                .or_else(|| d.get("title"))
        })
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            game_obj_opt
                .and_then(|g| g.get("examCode").or_else(|| g.get("title")))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string)
        })
        .or_else(|| source_exam_id.clone());

    let game_type = game_obj_opt
        .and_then(|g| {
            g.get("gameType")
                .or_else(|| g.get("GameType"))
                .or_else(|| g.get("examType"))
                .or_else(|| g.get("ExamType"))
                .or_else(|| g.get("gameId"))
        })
        .and_then(Value::as_i64);

    let instruction = data_obj_opt
        .and_then(|d| {
            d.get("gameDesc")
                .or_else(|| d.get("GameDesc"))
                .or_else(|| d.get("instruction"))
        })
        .or_else(|| game_obj_opt.and_then(|g| g.get("gameDesc").or_else(|| g.get("instruction"))))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let mut shared_media = Vec::new();
    let shared_context =
        extract_shared_context(game_obj_opt, data_obj_opt, &mut shared_media, &mut warnings);

    let mut questions = Vec::with_capacity(raw_questions.len());
    let mut skipped_count = 0usize;
    let mut schema_keys = BTreeSet::new();
    for k in root_obj.keys() {
        schema_keys.insert(format!("root.{k}"));
    }
    if let Some(g) = game_obj_opt {
        for k in g.keys() {
            schema_keys.insert(format!("game.{k}"));
        }
    }

    for (idx, item) in raw_questions.iter().enumerate() {
        let Some(q_obj) = item.as_object() else {
            skipped_count += 1;
            warnings.push(ParseWarning {
                question_index: Some(idx),
                code: "QUESTION_NOT_OBJECT".to_string(),
                message: format!("Câu #{idx} không phải object, đã bỏ qua."),
            });
            continue;
        };

        for k in q_obj.keys() {
            schema_keys.insert(format!("q.{k}"));
        }

        match parse_single_question(idx, q_obj, &shared_media, &mut warnings) {
            Some(q) => questions.push(q),
            None => skipped_count += 1,
        }
    }

    if questions.is_empty() {
        return Err(GenioError::Parse {
            code: "NO_VALID_QUESTIONS".to_string(),
            user_message: "Không có câu hỏi hợp lệ nào sau khi phân tích payload.".to_string(),
            technical_detail: format!("total_raw={}, skipped={skipped_count}", raw_questions.len()),
        });
    }

    let schema_fingerprint = {
        let mut h = Sha256::new();
        for key in &schema_keys {
            h.update(key.as_bytes());
            h.update(b"|");
        }
        hex::encode(h.finalize())
    };

    let payload_hash = compute_normalized_hash(
        source_exam_id.as_deref(),
        title.as_deref(),
        shared_context.as_ref(),
        &questions,
    );

    let snapshot = ExamSnapshot {
        id: Uuid::new_v4(),
        source,
        captured_at,
        source_exam_id,
        title,
        shared_context,
        shared_media,
        game_type,
        instruction,
        questions,
        warnings,
        payload_hash,
        schema_fingerprint,
    };

    let parsed_count = snapshot.questions.len();
    Ok(ParseReport {
        snapshot,
        total_raw_items: raw_questions.len(),
        parsed_count,
        skipped_count,
        redacted_fields_count,
    })
}

fn extract_question_array(obj: &Map<String, Value>) -> Option<&Vec<Value>> {
    obj.get("question")
        .or_else(|| obj.get("Question"))
        .or_else(|| obj.get("listQuestion"))
        .or_else(|| obj.get("list_question"))
        .or_else(|| obj.get("questions"))
        .and_then(Value::as_array)
}

fn extract_shared_context(
    game_obj_opt: Option<&Map<String, Value>>,
    data_obj_opt: Option<&Map<String, Value>>,
    shared_media: &mut Vec<MediaReference>,
    warnings: &mut Vec<ParseWarning>,
) -> Option<ContentBlock> {
    let mut blocks = Vec::new();
    let mut seen_clean = BTreeSet::new();

    if let Some(g) = game_obj_opt {
        for (field, forced_kind) in [
            ("audio", Some(MediaKind::Audio)),
            ("audioUrl", Some(MediaKind::Audio)),
            ("sound", Some(MediaKind::Audio)),
            ("image", Some(MediaKind::Image)),
            ("imageUrl", Some(MediaKind::Image)),
        ] {
            if let Some(raw_url) = g.get(field).and_then(Value::as_str)
                && let Some(mut mref) = validate_media_url(raw_url)
            {
                if let Some(fk) = forced_kind
                    && mref.kind == MediaKind::Other
                {
                    mref.kind = fk;
                }
                push_unique_media(shared_media, mref, 0, warnings);
            }
        }

        for key in [
            "Subject",
            "subject",
            "Description",
            "description",
            "passage",
            "Passage",
            "reading",
            "Reading",
            "content",
            "Content",
            "text",
        ] {
            if let Some(node) = g.get(key)
                && !node.is_null()
            {
                let blk = parse_content_node(node, 0, shared_media, warnings);
                if is_meaningful_context_block(&blk) {
                    let clean = blk.as_clean_text();
                    if seen_clean.insert(clean) {
                        blocks.push(blk);
                    }
                }
            }
        }
    }

    if blocks.is_empty()
        && let Some(d) = data_obj_opt
    {
        for key in [
            "Subject", "subject", "passage", "Passage", "reading", "Reading",
        ] {
            if let Some(node) = d.get(key)
                && !node.is_null()
            {
                let blk = parse_content_node(node, 0, shared_media, warnings);
                if is_meaningful_context_block(&blk) {
                    let clean = blk.as_clean_text();
                    if seen_clean.insert(clean) {
                        blocks.push(blk);
                    }
                }
            }
        }
    }

    match blocks.len() {
        0 => None,
        1 => blocks.into_iter().next(),
        _ => Some(ContentBlock::Composite(blocks)),
    }
}

fn is_meaningful_context_block(block: &ContentBlock) -> bool {
    match block {
        ContentBlock::PlainText(s) | ContentBlock::HtmlSanitized(s) => !s.trim().is_empty(),
        ContentBlock::Media(_) => false,
        ContentBlock::Composite(items) => items.iter().any(is_meaningful_context_block),
        ContentBlock::Unknown { .. } => false,
    }
}

fn parse_single_question(
    idx: usize,
    q_obj: &Map<String, Value>,
    shared_media: &[MediaReference],
    warnings: &mut Vec<ParseWarning>,
) -> Option<Question> {
    let id_val = q_obj
        .get("id")
        .or_else(|| q_obj.get("Id"))
        .or_else(|| q_obj.get("questionId"))
        .or_else(|| q_obj.get("QuestionId"))
        .or_else(|| q_obj.get("questId"));
    let id = match id_val {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => {
            warnings.push(ParseWarning {
                question_index: Some(idx),
                code: "MISSING_QUESTION_ID".to_string(),
                message: format!("Câu #{idx} thiếu `id`, dùng ID dự phòng."),
            });
            format!("q_idx_{idx}")
        }
    };

    let kind = q_obj
        .get("type")
        .or_else(|| q_obj.get("questionType"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
    let format = q_obj
        .get("exerciseFormat")
        .or_else(|| q_obj.get("ExerciseFormat"))
        .and_then(Value::as_i64);
    let points = q_obj
        .get("Point")
        .or_else(|| q_obj.get("point"))
        .and_then(Value::as_f64);

    let mut media = Vec::new();
    for (field, forced_kind) in [
        ("audio", Some(MediaKind::Audio)),
        ("audioUrl", Some(MediaKind::Audio)),
        ("sound", Some(MediaKind::Audio)),
        ("soundUrl", Some(MediaKind::Audio)),
        ("mp3", Some(MediaKind::Audio)),
        ("image", Some(MediaKind::Image)),
        ("imageUrl", Some(MediaKind::Image)),
        ("picture", Some(MediaKind::Image)),
        ("mediaUrl", None),
    ] {
        if let Some(raw_url) = q_obj.get(field).and_then(Value::as_str)
            && let Some(mut mref) = validate_media_url(raw_url)
        {
            if let Some(fk) = forced_kind
                && mref.kind == MediaKind::Other
            {
                mref.kind = fk;
            }
            push_unique_media(&mut media, mref, idx, warnings);
        }
    }

    let description = q_obj
        .get("Description")
        .or_else(|| q_obj.get("description"))
        .or_else(|| q_obj.get("subject"))
        .or_else(|| q_obj.get("Subject"))
        .or_else(|| q_obj.get("hint"))
        .filter(|v| !v.is_null())
        .map(|v| parse_content_node(v, idx, &mut media, warnings))
        .filter(|blk| !blk.as_clean_text().trim().is_empty());

    let prompt_node = q_obj
        .get("content")
        .or_else(|| q_obj.get("Content"))
        .or_else(|| q_obj.get("question"))
        .or_else(|| q_obj.get("Question"))
        .or_else(|| q_obj.get("text"))
        .or_else(|| q_obj.get("prompt"));
    let prompt = match prompt_node {
        Some(v) if !v.is_null() => parse_content_node(v, idx, &mut media, warnings),
        _ => {
            warnings.push(ParseWarning {
                question_index: Some(idx),
                code: "MISSING_QUESTION_CONTENT".to_string(),
                message: format!("Câu #{idx} (id={id}) thiếu trường `content`."),
            });
            ContentBlock::Unknown {
                kind: None,
                summary: "Thiếu nội dung câu hỏi".to_string(),
            }
        }
    };

    let mut choices = Vec::new();
    let ans_arr_opt = q_obj
        .get("ans")
        .or_else(|| q_obj.get("Ans"))
        .or_else(|| q_obj.get("answers"))
        .or_else(|| q_obj.get("listAns"))
        .or_else(|| q_obj.get("choices"))
        .or_else(|| q_obj.get("options"))
        .and_then(Value::as_array);
    if let Some(ans_arr) = ans_arr_opt {
        for (c_idx, ans_val) in ans_arr.iter().enumerate() {
            let label = index_to_choice_label(c_idx);
            let choice_id = ans_val
                .as_object()
                .and_then(|o| o.get("Id").or_else(|| o.get("id")))
                .and_then(|v| match v {
                    Value::Number(n) if n.as_i64().unwrap_or(0) > 0 => Some(n.to_string()),
                    Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                    _ => None,
                })
                .unwrap_or_else(|| label.clone());
            // Parse choice content into its own media list so image/audio choices stay bound
            // to their exact choice label (A/B/C/D) instead of polluting question-level media.
            let mut choice_media = Vec::new();
            let content = parse_content_node(ans_val, idx, &mut choice_media, warnings);
            for cm in choice_media {
                if !cm.safe_scheme && !media.iter().any(|existing| existing.url == cm.url) {
                    media.push(cm);
                }
            }
            choices.push(Choice {
                id: choice_id,
                label,
                content,
            });
        }
    }

    // Inherit safe shared game-level audio/image (e.g. shared listening track in `data.game.Subject`)
    for sm in shared_media {
        if sm.safe_scheme
            && matches!(sm.kind, MediaKind::Audio | MediaKind::Image)
            && !media.iter().any(|existing| existing.url == sm.url)
        {
            media.push(sm.clone());
        }
    }

    let mut source_metadata = SafeMetadata::default();
    let known = [
        "id",
        "Id",
        "questionId",
        "QuestionId",
        "questId",
        "Point",
        "point",
        "type",
        "questionType",
        "exerciseFormat",
        "ExerciseFormat",
        "Description",
        "description",
        "content",
        "Content",
        "ans",
        "Ans",
        "answers",
        "listAns",
        "choices",
        "options",
    ];
    for (k, v) in q_obj {
        if known.contains(&k.as_str()) || is_sensitive_key(k) {
            continue;
        }
        let val_str = match v {
            Value::Null => continue,
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) if s.len() <= 160 => s.clone(),
            Value::Array(a) if a.is_empty() => "[]".to_string(),
            _ => continue,
        };
        source_metadata.fields.insert(k.clone(), val_str);
    }

    Some(Question {
        id,
        index: idx,
        kind,
        format,
        description,
        prompt,
        media,
        choices,
        points,
        source_metadata,
    })
}

fn parse_content_node(
    node: &Value,
    q_idx: usize,
    media: &mut Vec<MediaReference>,
    warnings: &mut Vec<ParseWarning>,
) -> ContentBlock {
    match node {
        Value::String(s) => classify_text_or_media(s, None, q_idx, media, warnings),
        Value::Array(arr) => ContentBlock::Composite(
            arr.iter()
                .filter(|v| !v.is_null())
                .map(|v| parse_content_node(v, q_idx, media, warnings))
                .collect(),
        ),
        Value::Object(obj) => {
            // IOE ContentModel uses both `dataType` and `type` (`ContentType`: 1=Image, 2=Audio, 3=Video).
            let data_type = obj
                .get("dataType")
                .and_then(Value::as_i64)
                .filter(|&d| (1..=3).contains(&d))
                .or_else(|| {
                    obj.get("type")
                        .and_then(Value::as_i64)
                        .filter(|&t| (1..=3).contains(&t))
                })
                .or_else(|| obj.get("dataType").and_then(Value::as_i64));

            let str_field = obj
                .get("content")
                .or_else(|| obj.get("Content"))
                .or_else(|| obj.get("text"))
                .or_else(|| obj.get("Text"))
                .or_else(|| obj.get("value"))
                .or_else(|| obj.get("html"))
                .or_else(|| obj.get("label"))
                .and_then(Value::as_str);

            if let Some(raw_content) = str_field {
                classify_text_or_media(raw_content, data_type, q_idx, media, warnings)
            } else if let Some(inner) = obj
                .get("content")
                .or_else(|| obj.get("Content"))
                .filter(|v| v.is_object() || v.is_array())
            {
                parse_content_node(inner, q_idx, media, warnings)
            } else {
                ContentBlock::Unknown {
                    kind: data_type.map(|d| d.to_string()),
                    summary: "Node không có text content".to_string(),
                }
            }
        }
        other => ContentBlock::Unknown {
            kind: None,
            summary: other.to_string(),
        },
    }
}

fn push_unique_media(
    media: &mut Vec<MediaReference>,
    mref: MediaReference,
    q_idx: usize,
    warnings: &mut Vec<ParseWarning>,
) {
    if !mref.safe_scheme {
        warnings.push(ParseWarning {
            question_index: Some(q_idx),
            code: "UNSAFE_MEDIA_URL".to_string(),
            message: format!("Đã chặn URL media không an toàn ở câu #{q_idx}."),
        });
    }
    if !media.iter().any(|existing| existing.url == mref.url) {
        media.push(mref);
    }
}

fn extract_inline_html_media(
    sanitized_html: &str,
    q_idx: usize,
    media: &mut Vec<MediaReference>,
    warnings: &mut Vec<ParseWarning>,
) {
    let lower = sanitized_html.to_ascii_lowercase();
    let mut cursor = 0usize;
    while let Some(rel) = lower[cursor..].find("src=") {
        let pos = cursor + rel + 4;
        let rest = &sanitized_html[pos..];
        let trimmed = rest.trim_start();
        let url_candidate = if let Some(stripped) = trimmed.strip_prefix('"') {
            stripped.split('"').next()
        } else if let Some(stripped) = trimmed.strip_prefix('\'') {
            stripped.split('\'').next()
        } else {
            None
        };
        if let Some(cand) = url_candidate
            && let Some(mut mref) = validate_media_url(cand)
        {
            if mref.kind == MediaKind::Other {
                let before = &lower[..cursor + rel];
                if before.rfind("<img") > before.rfind("<audio") {
                    mref.kind = MediaKind::Image;
                } else if before.rfind("<audio").is_some() {
                    mref.kind = MediaKind::Audio;
                }
            }
            push_unique_media(media, mref, q_idx, warnings);
        }
        cursor = pos;
    }
}

fn classify_text_or_media(
    raw: &str,
    data_type: Option<i64>,
    q_idx: usize,
    media: &mut Vec<MediaReference>,
    warnings: &mut Vec<ParseWarning>,
) -> ContentBlock {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let looks_like_url = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with("javascript:")
        || lower.starts_with("file:");

    if (looks_like_url || matches!(data_type, Some(1..=3)))
        && let Some(mut mref) = validate_media_url(trimmed)
    {
        if mref.kind == MediaKind::Other {
            mref.kind = match data_type {
                Some(1) => MediaKind::Image,
                Some(2) => MediaKind::Audio,
                Some(3) => MediaKind::Video,
                _ => MediaKind::Other,
            };
        }
        push_unique_media(media, mref.clone(), q_idx, warnings);
        return ContentBlock::Media(mref);
    }

    if trimmed.contains('<') && trimmed.contains('>') {
        let sanitized = sanitize_html_fragment(trimmed);
        extract_inline_html_media(&sanitized, q_idx, media, warnings);
        ContentBlock::HtmlSanitized(sanitized)
    } else {
        ContentBlock::PlainText(trimmed.to_string())
    }
}

fn index_to_choice_label(idx: usize) -> String {
    if idx < 26 {
        ((b'A' + idx as u8) as char).to_string()
    } else {
        format!("C{}", idx + 1)
    }
}

fn compute_normalized_hash(
    source_exam_id: Option<&str>,
    title: Option<&str>,
    shared_context: Option<&ContentBlock>,
    questions: &[Question],
) -> String {
    let mut h = Sha256::new();
    h.update(source_exam_id.unwrap_or("").as_bytes());
    h.update(b"\n");
    h.update(title.unwrap_or("").as_bytes());
    h.update(b"\n");
    if let Some(ctx) = shared_context
        && let Ok(json) = serde_json::to_vec(ctx)
    {
        h.update(&json);
        h.update(b"\n");
    }
    if let Ok(json) = serde_json::to_vec(questions) {
        h.update(&json);
    }
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variable_valid_fixture_and_redacts_secrets() {
        let bytes = include_bytes!("../../../tests/fixtures/sanitized/valid_variable_exam.json");
        let report = parse_json_bytes(
            bytes,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .expect("should parse valid variable exam");

        assert_eq!(report.parsed_count, 3);
        assert_eq!(report.snapshot.questions[0].choices.len(), 4);
        assert_eq!(report.snapshot.questions[1].choices.len(), 2);
        assert_eq!(report.snapshot.questions[2].choices.len(), 0);
        assert_eq!(report.snapshot.questions[0].media.len(), 1);
        assert!(report.snapshot.questions[0].media[0].safe_scheme);

        // HTML script tag must be stripped
        let desc = report.snapshot.questions[1]
            .description
            .as_ref()
            .unwrap()
            .as_plain_text();
        assert!(!desc.contains("<script>"));
        assert!(!desc.contains("alert(1)"));

        // Sensitive key apiKey on Q3 must not enter source_metadata
        assert!(
            !report.snapshot.questions[2]
                .source_metadata
                .fields
                .contains_key("apiKey")
        );
        assert!(
            report.snapshot.questions[2]
                .source_metadata
                .fields
                .contains_key("customExtraField")
        );
        assert!(report.redacted_fields_count > 0);
    }

    #[test]
    fn rejects_missing_data_and_invalid_question_array() {
        let missing = include_bytes!("../../../tests/fixtures/sanitized/missing_data.json");
        assert!(
            parse_json_bytes(
                missing,
                CaptureSource::JsonImport,
                Utc::now(),
                ParserOptions::default()
            )
            .is_err()
        );

        let bad_q = include_bytes!("../../../tests/fixtures/sanitized/invalid_question_type.json");
        assert!(
            parse_json_bytes(
                bad_q,
                CaptureSource::JsonImport,
                Utc::now(),
                ParserOptions::default()
            )
            .is_err()
        );

        let empty_q = include_bytes!("../../../tests/fixtures/sanitized/empty_questions.json");
        assert!(
            parse_json_bytes(
                empty_q,
                CaptureSource::JsonImport,
                Utc::now(),
                ParserOptions::default()
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_unsafe_media_schemes_and_oversized_payload() {
        let m1 = validate_media_url("javascript:alert(1)").unwrap();
        assert!(!m1.safe_scheme);
        let m2 = validate_media_url("file:///C:/secret.txt").unwrap();
        assert!(!m2.safe_scheme);
        let m3 = validate_media_url("https://cdn.example.invalid/a.mp3").unwrap();
        assert!(m3.safe_scheme);
        assert_eq!(m3.kind, MediaKind::Audio);

        let tiny_opts = ParserOptions {
            max_payload_bytes: 10,
        };
        assert!(
            parse_json_bytes(
                b"{\"data\":{\"game\":{\"question\":[]}}}",
                CaptureSource::JsonImport,
                Utc::now(),
                tiny_opts
            )
            .is_err()
        );
    }

    #[test]
    fn parses_single_variable_choices_and_future_variant_fixtures() {
        let missing_game = include_bytes!("../../../tests/fixtures/sanitized/missing_game.json");
        assert!(
            parse_json_bytes(
                missing_game,
                CaptureSource::JsonImport,
                Utc::now(),
                ParserOptions::default()
            )
            .is_err()
        );

        let single = include_bytes!("../../../tests/fixtures/sanitized/single_question.json");
        let r_single = parse_json_bytes(
            single,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(r_single.parsed_count, 1);
        assert_eq!(r_single.snapshot.questions[0].choices.len(), 3);

        let var = include_bytes!("../../../tests/fixtures/sanitized/variable_choices.json");
        let r_var = parse_json_bytes(
            var,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(r_var.parsed_count, 4);
        assert_eq!(r_var.snapshot.questions[0].choices.len(), 0);
        assert_eq!(r_var.snapshot.questions[1].choices.len(), 2);
        assert_eq!(r_var.snapshot.questions[2].choices.len(), 3);
        assert_eq!(r_var.snapshot.questions[3].choices.len(), 5);
        let q3_txt = r_var.snapshot.questions[2].prompt.as_plain_text();
        assert!(!q3_txt.contains("onerror="));
        assert!(!q3_txt.contains("<iframe"));
        assert!(!r_var.snapshot.questions[3].media[0].safe_scheme);

        let future = include_bytes!("../../../tests/fixtures/sanitized/future_variant.json");
        let r_fut = parse_json_bytes(
            future,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(
            r_fut.snapshot.title.as_deref(),
            Some("Future Variant Schema")
        );
        assert_eq!(r_fut.snapshot.questions[0].choices[0].id, "501");
    }

    #[test]
    fn payload_hash_ignores_account_token_and_user_fields() {
        let a = br#"{"data":{"token":"tokA","user":{"AccountId":1},"game":{"question":[{"id":1,"content":{"content":"Hi"},"ans":[]}]}}}"#;
        let b = br#"{"data":{"token":"tokB","user":{"AccountId":999},"game":{"question":[{"id":1,"content":{"content":"Hi"},"ans":[]}]}}}"#;
        let ra = parse_json_bytes(
            a,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        let rb = parse_json_bytes(
            b,
            CaptureSource::JsonImport,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(ra.snapshot.payload_hash, rb.snapshot.payload_hash);
    }

    #[test]
    fn cleans_ioe_underlines_entities_and_extracts_inline_html_media() {
        let payload = br#"{
            "data": {
                "exam": {
                    "examCode": "IOE-TEST-01",
                    "listQuestion": [
                        {
                            "id": 9001,
                            "type": 10,
                            "Description": "<p>Choose&nbsp;the underlined&amp;part: <img src=\"https://cdn.example.invalid/pic.png\" /></p>",
                            "content": { "content": "c<u>a</u>t", "dataType": 0 },
                            "audio": "https://cdn.example.invalid/listen.mp3",
                            "ans": [
                                { "Id": 1, "content": "<u>ch</u>air" },
                                { "Id": 2, "content": "<u>ch</u>emistry" }
                            ]
                        }
                    ]
                }
            }
        }"#;
        let rep = parse_json_bytes(
            payload,
            CaptureSource::BrowserCdp,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        let q = &rep.snapshot.questions[0];
        assert_eq!(q.ioe_type_label(), "Nghe chọn đáp án");
        assert_eq!(q.prompt.as_clean_text(), "c【a】t");
        assert_eq!(q.choices[0].content.as_clean_text(), "【ch】air");
        assert!(
            q.description
                .as_ref()
                .unwrap()
                .as_clean_text()
                .contains("Choose the underlined&part:")
        );
        assert_eq!(
            q.first_safe_audio_url().as_deref(),
            Some("https://cdn.example.invalid/listen.mp3")
        );
        assert_eq!(
            q.first_safe_image_url().as_deref(),
            Some("https://cdn.example.invalid/pic.png")
        );
    }

    #[test]
    fn parses_ioe_game_subject_reading_passage_shared_audio_and_numeric_entities() {
        let reading_payload = br#"{
            "code": 0,
            "data": {
                "excersiseName": "An khe tra vang",
                "gameDesc": "Read the passage and choose A, B, C or D.",
                "game": {
                    "examType": 1,
                    "examKey": "20260822C793C8.00110",
                    "Subject": {
                        "dataType": 0,
                        "type": 4,
                        "content": "<p>Researchers recently gave 1,000 people a questionnaire about &#8216;Cities of The Future&#8217;.</p>"
                    },
                    "question": [
                        {
                            "id": 1573054,
                            "type": 10,
                            "exerciseFormat": 9,
                            "Description": { "dataType": 0, "type": 0, "content": "" },
                            "content": { "dataType": 0, "type": 0, "content": "What were some people anxious about?" },
                            "ans": [
                                { "Id": 1405695, "dataType": 0, "content": "<u style=\"color:red\">th</u>ink" },
                                { "Id": 1405696, "dataType": 0, "content": "Dark, dangerous places" }
                            ]
                        }
                    ]
                }
            }
        }"#;

        let rep = parse_json_bytes(
            reading_payload,
            CaptureSource::BrowserCdp,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        let passage = rep
            .snapshot
            .shared_context_text()
            .expect("shared reading passage must be captured from data.game.Subject");
        assert!(passage.contains("Researchers recently gave 1,000 people"));
        assert!(passage.contains('\u{2018}'));
        assert_eq!(
            rep.snapshot.instruction.as_deref(),
            Some("Read the passage and choose A, B, C or D.")
        );
        assert_eq!(rep.snapshot.game_type, Some(1));
        assert!(rep.snapshot.questions[0].description.is_none());
        assert_eq!(
            rep.snapshot.questions[0].choices[0].content.as_clean_text(),
            "【th】ink"
        );

        // Shared audio on data.game.Subject (`type: 2`) propagates to all questions
        let listening_payload = br#"{
            "code": 0,
            "data": {
                "game": {
                    "examKey": "LISTEN-1",
                    "Subject": {
                        "dataType": 0,
                        "type": 2,
                        "content": "https://cdn.example.invalid/shared-track"
                    },
                    "question": [
                        {
                            "questionId": 42,
                            "type": 10,
                            "content": { "content": "Who is talking?" },
                            "answers": [
                                { "id": 1, "text": "Alice" },
                                { "id": 2, "text": "Bob" }
                            ]
                        }
                    ]
                }
            }
        }"#;
        let rep_audio = parse_json_bytes(
            listening_payload,
            CaptureSource::BrowserCdp,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(rep_audio.snapshot.questions[0].id, "42");
        assert_eq!(
            rep_audio.snapshot.questions[0]
                .first_safe_audio_url()
                .as_deref(),
            Some("https://cdn.example.invalid/shared-track")
        );
        assert_eq!(
            rep_audio.snapshot.questions[0].ioe_type_label(),
            "Nghe chọn đáp án"
        );
    }

    #[test]
    fn parses_thi_thu_sorting_type5_and_image_choices_without_polluting_question_media() {
        let payload = br#"{
            "IsSuccessed": true,
            "data": {
                "game": {
                    "gameId": 15,
                    "examKey": "THITHU-2026",
                    "question": [
                        {
                            "id": 5001,
                            "type": 5,
                            "Description": { "type": 0, "content": "" },
                            "content": { "type": 0, "content": "" },
                            "ans": [
                                { "Id": 1, "type": 0, "content": "school" },
                                { "Id": 2, "type": 0, "content": "I" },
                                { "Id": 3, "type": 0, "content": "to" },
                                { "Id": 4, "type": 0, "content": "go" },
                                { "Id": 5, "type": 0, "content": "." }
                            ]
                        },
                        {
                            "id": 5002,
                            "type": 10,
                            "Description": { "type": 2, "content": "//cdn.ioe.vn/listen/q2.mp3" },
                            "content": { "type": 0, "content": "Listen and choose the right picture." },
                            "ans": [
                                { "Id": 10, "type": 1, "content": "https://cdn.ioe.vn/img/a.jpg" },
                                { "Id": 11, "type": 1, "content": "https://cdn.ioe.vn/img/b.jpg" }
                            ]
                        }
                    ]
                }
            }
        }"#;
        let mut with_bom = vec![0xEF, 0xBB, 0xBF];
        with_bom.extend_from_slice(payload);

        let rep = parse_json_bytes(
            &with_bom,
            CaptureSource::BrowserCdp,
            Utc::now(),
            ParserOptions::default(),
        )
        .unwrap();
        assert_eq!(rep.snapshot.game_type, Some(15));

        let q_sort = &rep.snapshot.questions[0];
        assert_eq!(
            q_sort.detect_mode(rep.snapshot.game_type),
            genio_domain::QuestionMode::SentenceSort
        );
        assert_eq!(
            q_sort.ioe_type_label_for(rep.snapshot.game_type),
            "Sắp xếp câu"
        );
        assert_eq!(q_sort.choices.len(), 5);

        let q_img = &rep.snapshot.questions[1];
        assert_eq!(
            q_img.first_safe_audio_url().as_deref(),
            Some("https://cdn.ioe.vn/listen/q2.mp3")
        );
        // Choice images must NOT pollute question-level first_safe_image_url()
        assert!(q_img.first_safe_image_url().is_none());
        assert!(q_img.has_multimodal_media());
        assert_eq!(
            q_img.choices[0].safe_media_ref().map(|m| m.url.as_str()),
            Some("https://cdn.ioe.vn/img/a.jpg")
        );
        assert_eq!(q_img.choices[1].display_text(), "[🖼 Hình B]");
    }
}
