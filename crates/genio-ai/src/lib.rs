use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use genio_domain::{
    AnalysisBatchRecord, AnalysisJob, AnalysisMode, AnalysisResultRecord, AppEvent, Choice,
    ExamSnapshot, GenioError, JobFailureSummary, JobProgress, JobState, MatchingPair, MediaKind,
    ParsedAnswerSet, ProviderKind, ProviderProfile, ProviderProgress, ProviderRequest, Question,
    QuestionMode, RawAnswerItem, ResultSummary, ValidatedAnswerItem, ValidationStatus,
    parse_matching_pairs,
};
use genio_providers::{MediaFetchCache, ProviderRouter, fetch_batch_media_attachments};
use genio_secrets::SecretStore;
use genio_storage::StorageHandle;
use genio_telemetry::{LogLevel, RedactedLogStore, redact_text};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const MAX_QUESTIONS_PER_BATCH: usize = 15;
const MAX_MULTIMODAL_QUESTIONS_PER_BATCH: usize = 8;

/// Strict OpenAPI-subset JSON schema for Gemini `generationConfig.responseSchema`.
/// Guarantees valid structured JSON output at the decoder level.
pub fn answer_response_schema_json() -> String {
    json!({
        "type": "OBJECT",
        "properties": {
            "schema_version": { "type": "INTEGER" },
            "items": {
                "type": "ARRAY",
                "items": {
                    "type": "OBJECT",
                    "properties": {
                        "question_id": { "type": "STRING" },
                        "suggested_answer": { "type": "STRING" },
                        "explanation": { "type": "STRING" },
                        "status": {
                            "type": "STRING",
                            "enum": ["answered", "ambiguous", "unanswerable"]
                        },
                        "pairs": {
                            "type": "ARRAY",
                            "items": {
                                "type": "OBJECT",
                                "properties": {
                                    "left": { "type": "STRING" },
                                    "right": { "type": "STRING" }
                                },
                                "required": ["left", "right"]
                            }
                        },
                        "warnings": {
                            "type": "ARRAY",
                            "items": { "type": "STRING" }
                        }
                    },
                    "required": ["question_id", "suggested_answer", "explanation", "status"]
                }
            }
        },
        "required": ["schema_version", "items"]
    })
    .to_string()
}

pub fn build_batches(questions: &[Question], max_batch_chars: usize) -> Vec<Vec<Question>> {
    let budget = max_batch_chars.max(1);
    let mut batches = Vec::new();
    let mut current = Vec::new();
    let mut current_chars = 0usize;
    let mut current_has_media = false;

    for q in questions {
        let est = estimate_question_chars(q);
        let q_has_media = q.has_multimodal_media();
        let cap = if current_has_media || q_has_media {
            MAX_MULTIMODAL_QUESTIONS_PER_BATCH
        } else {
            MAX_QUESTIONS_PER_BATCH
        };
        if !current.is_empty() && (current_chars + est > budget || current.len() >= cap) {
            batches.push(std::mem::take(&mut current));
            current_chars = 0;
            current_has_media = false;
        }
        current_chars += est;
        current_has_media |= q_has_media;
        current.push(q.clone());
    }
    if !current.is_empty() {
        batches.push(current);
    }
    batches
}

fn estimate_question_chars(q: &Question) -> usize {
    let mut len = q.id.len() + q.prompt.as_plain_text().len() + 120;
    if let Some(ref d) = q.description {
        len += d.as_plain_text().len();
    }
    for c in &q.choices {
        len += c.label.len() + c.content.as_plain_text().len() + 30;
    }
    len
}

pub fn build_prompt_request(
    batch: &[Question],
    mode: AnalysisMode,
    send_raw_media: bool,
) -> ProviderRequest {
    build_prompt_request_with_context(batch, mode, send_raw_media, None, None, None)
}

pub fn build_prompt_request_with_context(
    batch: &[Question],
    mode: AnalysisMode,
    send_raw_media: bool,
    shared_context: Option<&str>,
    exam_instruction: Option<&str>,
    game_type: Option<i64>,
) -> ProviderRequest {
    let mode_instruction = match mode {
        AnalysisMode::QuickAnswer => {
            "Mode: Quick Answer (FASTEST). Return the exact answer immediately with an ultra-short Vietnamese hint (<= 10 words) in explanation. If truly uncertain, set status=\"ambiguous\"."
        }
        AnalysisMode::Explain => {
            "Mode: Explain. Provide the exact suggested answer and a concise, clear Vietnamese explanation (1-2 short sentences)."
        }
        AnalysisMode::DeepReview => {
            "Mode: Deep Review. Explain grammar/vocabulary/reading/audio clues in Vietnamese and briefly explain why distractors are wrong."
        }
    };

    let system_prompt = format!(
        "You are an expert educational study assistant for Vietnamese IOE (Internet Olympiads of English) exams. {mode_instruction}\n\
         Rules for IOE question modes (follow each question's `mode` field strictly):\n\
         - Reading comprehension: If a SHARED READING PASSAGE is provided, base ALL answers strictly on the facts in that passage.\n\
         - Multimodal audio & images: If audio clips or images are attached for a `question_id` (or for choices A/B/C/D), LISTEN carefully to the audio and INSPECT every image before answering. Never guess when media is attached; cite the exact heard clue or visual detail briefly in Vietnamese `explanation`.\n\
         - `multiple_choice`: Return ONLY the single choice letter (A, B, C, or D) in `suggested_answer`. 【text】 marks underlined letters for pronunciation/stress/error questions — verify IPA phonemes carefully.\n\
         - `true_false`: Return \"True\" or \"False\" (or the matching choice letter if `choices` are provided).\n\
         - `fill_in_blank`: '*' or '___' marks missing letters/words (check `blank_count` and `blank_char_counts`).\n\
           * If a blank is INSIDE a word (e.g. `c*t`, `sc**ol`), return ONLY the exact missing letter(s) (`a`, `ho`) and write the complete word in `explanation`.\n\
           * If a blank is a whole word (e.g. `I go to ____ every day.`), return ONLY the exact missing word (`school`).\n\
           * If `blank_count` > 1 (multiple blanks in one item), return each answer in order separated by \", \".\n\
         - `sentence_sort`: Combine ALL given `word_tiles` (use EVERY tile once, keeping exact words/contractions/punctuation) into the complete, grammatically correct English sentence in `suggested_answer`. NEVER return a single choice letter like \"A\".\n\
         - `matching_pairs`: Match every pair accurately. Populate `pairs` as [{{\"left\":\"...\",\"right\":\"...\"}}] AND put `left -> right` lines in `suggested_answer`.\n\
         - `remove_extra_letter`: Return ONLY the extra letter to remove (and write the corrected word in `explanation`).\n\
         - `fix_error`: Return the exact wrong/corrected word or corrected sentence as requested.\n\
         - `open_short_answer`: Return the exact English word or short phrase.\n\
         CRITICAL OUTPUT RULES:\n\
         1. Return STRICT JSON ONLY matching the schema: {{\"schema_version\":1,\"items\":[{{\"question_id\":\"<exact input question_id string>\",\"suggested_answer\":\"<answer>\",\"pairs\":[],\"explanation\":\"<Vietnamese text>\",\"status\":\"answered\",\"warnings\":[]}}]}}\n\
         2. Copy every `question_id` EXACTLY as a string from the input array (never replace with 1, 2, 3).\n\
         3. Return exactly ONE item per input question in the same order."
    );

    let safe_questions: Vec<_> = batch
        .iter()
        .map(|q| {
            let q_mode = q.detect_mode(game_type);
            let mode_str = match q_mode {
                QuestionMode::MultipleChoice => "multiple_choice",
                QuestionMode::TrueFalse => "true_false",
                QuestionMode::FillInBlank => "fill_in_blank",
                QuestionMode::SentenceSort => "sentence_sort",
                QuestionMode::MatchingPairs => "matching_pairs",
                QuestionMode::RemoveExtraLetter => "remove_extra_letter",
                QuestionMode::FixError => "fix_error",
                QuestionMode::OpenShortAnswer => "open_short_answer",
            };

            let mut obj = serde_json::Map::new();
            obj.insert("question_id".into(), json!(q.id));
            obj.insert("index".into(), json!(q.index + 1));
            obj.insert("mode".into(), json!(mode_str));
            if let Some(ref k) = q.kind {
                obj.insert("question_type".into(), json!(k));
            }
            if let Some(f) = q.format {
                obj.insert("exercise_format".into(), json!(f));
            }
            if let Some(gt) = game_type {
                obj.insert("game_type".into(), json!(gt));
            }
            if let Some(ref d) = q.description {
                let txt = d.as_clean_text();
                let trimmed = txt.trim();
                if !trimmed.is_empty()
                    && !matches!(trimmed, "[🔊 Audio]" | "[🖼 Image]" | "[🎬 Video]")
                {
                    obj.insert("description".into(), json!(trimmed));
                }
            }

            let clean_prompt = q.prompt.as_clean_text();
            let blank_runs = q.blank_run_lengths();
            let star_count = clean_prompt.chars().filter(|&c| c == '*').count();
            let num_t_char = q
                .source_metadata
                .fields
                .get("numTChar")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let blank_chars = num_t_char.max(star_count);
            if !blank_runs.is_empty() {
                obj.insert("blank_count".into(), json!(blank_runs.len()));
                obj.insert("blank_char_counts".into(), json!(blank_runs));
            }
            if blank_chars > 0 {
                obj.insert("blank_chars".into(), json!(blank_chars));
            }
            obj.insert("prompt".into(), json!(clean_prompt));

            if !q.choices.is_empty() {
                match q_mode {
                    QuestionMode::SentenceSort => {
                        let tiles: Vec<String> = q
                            .choices
                            .iter()
                            .map(|c| c.content.as_clean_text())
                            .filter(|s| !s.trim().is_empty())
                            .collect();
                        obj.insert("word_tiles".into(), json!(tiles));
                    }
                    QuestionMode::MatchingPairs => {
                        let items: Vec<_> = q
                            .choices
                            .iter()
                            .map(|c| {
                                json!({
                                    "id": c.id,
                                    "label": c.label,
                                    "text": c.display_text(),
                                })
                            })
                            .collect();
                        obj.insert("matching_items".into(), json!(items));
                    }
                    _ => {
                        let choices: Vec<_> = q
                            .choices
                            .iter()
                            .map(|c| {
                                let text = if let Some(m) = c.safe_media_ref() {
                                    match m.kind {
                                        MediaKind::Image => format!(
                                            "Image choice {} (see attached image for question_id={} choice {})",
                                            c.label, q.id, c.label
                                        ),
                                        MediaKind::Audio => format!(
                                            "Audio choice {} (see attached audio for question_id={} choice {})",
                                            c.label, q.id, c.label
                                        ),
                                        _ => c.display_text(),
                                    }
                                } else {
                                    c.content.as_clean_text()
                                };
                                json!({
                                    "id": c.id,
                                    "label": c.label,
                                    "text": text,
                                })
                            })
                            .collect();
                        obj.insert("choices".into(), json!(choices));
                    }
                }
            }

            let has_audio = q.first_safe_audio_url().is_some()
                || q.choices
                    .iter()
                    .any(|c| c.safe_media_ref().is_some_and(|m| m.kind == MediaKind::Audio));
            let has_image = q.first_safe_image_url().is_some()
                || q.choices
                    .iter()
                    .any(|c| c.safe_media_ref().is_some_and(|m| m.kind == MediaKind::Image));
            if has_audio {
                obj.insert("has_audio".into(), json!(true));
            }
            if has_image {
                obj.insert("has_image".into(), json!(true));
            }
            if send_raw_media {
                let mut media_urls: Vec<String> = q
                    .media
                    .iter()
                    .filter(|m| m.safe_scheme)
                    .map(|m| m.url.clone())
                    .collect();
                for c in &q.choices {
                    if let Some(m) = c.safe_media_ref()
                        && !media_urls.contains(&m.url)
                    {
                        media_urls.push(m.url.clone());
                    }
                }
                if !media_urls.is_empty() {
                    obj.insert("media_urls".into(), json!(media_urls));
                }
            }
            Value::Object(obj)
        })
        .collect();

    let questions_json =
        serde_json::to_string(&safe_questions).unwrap_or_else(|_| "[]".to_string());

    let mut user_prompt = String::new();
    if let Some(inst) = exam_instruction.map(str::trim).filter(|s| !s.is_empty()) {
        user_prompt.push_str("EXAM INSTRUCTION:\n");
        user_prompt.push_str(inst);
        user_prompt.push_str("\n\n");
    }
    if let Some(ctx) = shared_context.map(str::trim).filter(|s| !s.is_empty()) {
        user_prompt
            .push_str("SHARED READING PASSAGE / CONTEXT (applies to all questions below):\n");
        user_prompt.push_str(ctx);
        user_prompt.push_str("\n\n");
    }
    user_prompt.push_str(&format!(
        "Analyze {} question(s) and return STRICT JSON:\n{}",
        batch.len(),
        questions_json
    ));

    ProviderRequest {
        system_prompt,
        user_prompt,
        questions_json,
        expect_json: true,
        response_schema_json: Some(answer_response_schema_json()),
        media_attachments: Vec::new(),
    }
}

pub fn parse_model_answer_set(raw_text: &str) -> Result<ParsedAnswerSet, GenioError> {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return Err(GenioError::Validation {
            code: "INVALID_AI_JSON".to_string(),
            user_message: "AI trả về nội dung rỗng.".to_string(),
            technical_detail: "empty model response".to_string(),
        });
    }

    let json_slice = strip_markdown_json_fence(trimmed);

    // Stage 1: Direct or lightly cleaned JSON Value parse
    let mut candidates: Vec<String> = Vec::with_capacity(4);
    candidates.push(json_slice.to_string());
    if let (Some(start), Some(end)) = (json_slice.find('{'), json_slice.rfind('}'))
        && start < end
    {
        candidates.push(json_slice[start..=end].to_string());
    }
    if let (Some(start), Some(end)) = (json_slice.find('['), json_slice.rfind(']'))
        && start < end
    {
        candidates.push(json_slice[start..=end].to_string());
    }

    for cand in &candidates {
        if let Ok(val) = serde_json::from_str::<Value>(cand)
            && let Some(parsed) = parse_answer_set_from_value(&val)
        {
            return Ok(parsed);
        }
        let no_trailing = remove_trailing_commas(cand);
        if no_trailing != *cand
            && let Ok(val) = serde_json::from_str::<Value>(&no_trailing)
            && let Some(parsed) = parse_answer_set_from_value(&val)
        {
            return Ok(parsed);
        }
    }

    // Stage 2: Salvage every complete item object even if the response was truncated (e.g. MAX_TOKENS)
    let mut seen = HashSet::new();
    let salvaged = extract_completed_items_from_stream_prefix(json_slice, &mut seen);
    if !salvaged.is_empty() {
        return Ok(ParsedAnswerSet {
            schema_version: 1,
            items: salvaged,
        });
    }

    Err(GenioError::Validation {
        code: "INVALID_AI_JSON".to_string(),
        user_message: "AI trả về kết quả không đúng định dạng JSON schema.".to_string(),
        technical_detail: format!(
            "Could not parse ParsedAnswerSet from {} chars",
            trimmed.len()
        ),
    })
}

fn parse_answer_set_from_value(val: &Value) -> Option<ParsedAnswerSet> {
    match val {
        Value::Array(arr) => {
            let items: Vec<RawAnswerItem> =
                arr.iter().filter_map(parse_raw_item_from_value).collect();
            if items.is_empty() && !arr.is_empty() {
                return None;
            }
            Some(ParsedAnswerSet {
                schema_version: 1,
                items,
            })
        }
        Value::Object(map) => {
            let schema_version = map
                .get("schema_version")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(1);

            for key in ["items", "answers", "results", "questions", "output"] {
                if let Some(arr) = map.get(key).and_then(Value::as_array) {
                    let items: Vec<RawAnswerItem> =
                        arr.iter().filter_map(parse_raw_item_from_value).collect();
                    if !items.is_empty() || arr.is_empty() {
                        return Some(ParsedAnswerSet {
                            schema_version,
                            items,
                        });
                    }
                }
            }

            if let Some(data_val) = map.get("data")
                && let Some(nested) = parse_answer_set_from_value(data_val)
            {
                return Some(nested);
            }

            // Single unwrapped item object
            if let Some(single) = parse_raw_item_from_value(val) {
                return Some(ParsedAnswerSet {
                    schema_version,
                    items: vec![single],
                });
            }
            None
        }
        _ => None,
    }
}

fn value_to_id_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn value_to_answer_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().filter_map(value_to_answer_string).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join(", "))
            }
        }
        Value::Object(obj) => obj
            .get("label")
            .or_else(|| obj.get("answer"))
            .or_else(|| obj.get("text"))
            .or_else(|| obj.get("value"))
            .or_else(|| obj.get("id"))
            .and_then(value_to_answer_string),
    }
}

fn parse_pairs_from_value(v: Option<&Value>) -> Vec<MatchingPair> {
    let Some(Value::Array(arr)) = v else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in arr {
        match entry {
            Value::Object(o) => {
                let left = o
                    .get("left")
                    .or_else(|| o.get("from"))
                    .or_else(|| o.get("source"))
                    .or_else(|| o.get("key"))
                    .or_else(|| o.get("a"))
                    .and_then(value_to_answer_string);
                let right = o
                    .get("right")
                    .or_else(|| o.get("to"))
                    .or_else(|| o.get("target"))
                    .or_else(|| o.get("value"))
                    .or_else(|| o.get("b"))
                    .and_then(value_to_answer_string);
                if let (Some(l), Some(r)) = (left, right) {
                    out.push(MatchingPair { left: l, right: r });
                }
            }
            Value::Array(pair_arr) if pair_arr.len() == 2 => {
                if let (Some(l), Some(r)) = (
                    value_to_answer_string(&pair_arr[0]),
                    value_to_answer_string(&pair_arr[1]),
                ) {
                    out.push(MatchingPair { left: l, right: r });
                }
            }
            Value::String(s) => {
                out.extend(parse_matching_pairs(s));
            }
            _ => {}
        }
    }
    out
}

fn parse_warnings_from_value(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(arr)) => arr.iter().filter_map(value_to_answer_string).collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
        _ => Vec::new(),
    }
}

fn parse_raw_item_from_value(val: &Value) -> Option<RawAnswerItem> {
    let obj = val.as_object()?;
    let question_id = obj
        .get("question_id")
        .or_else(|| obj.get("id"))
        .or_else(|| obj.get("qid"))
        .or_else(|| obj.get("questionId"))
        .or_else(|| obj.get("question_index"))
        .or_else(|| obj.get("index"))
        .and_then(value_to_id_string)?;

    let suggested_answer = obj
        .get("suggested_answer")
        .or_else(|| obj.get("answer"))
        .or_else(|| obj.get("ans"))
        .or_else(|| obj.get("correct_answer"))
        .or_else(|| obj.get("selected_answer"))
        .or_else(|| obj.get("choice"))
        .or_else(|| obj.get("option"))
        .and_then(value_to_answer_string);

    let explanation = obj
        .get("explanation")
        .or_else(|| obj.get("reason"))
        .or_else(|| obj.get("note"))
        .or_else(|| obj.get("rationale"))
        .or_else(|| obj.get("explain"))
        .and_then(value_to_answer_string);

    let status = obj.get("status").and_then(value_to_answer_string);

    let pairs = parse_pairs_from_value(
        obj.get("pairs")
            .or_else(|| obj.get("matching_pairs"))
            .or_else(|| obj.get("matches")),
    );

    let warnings = parse_warnings_from_value(obj.get("warnings").or_else(|| obj.get("warning")));

    Some(RawAnswerItem {
        question_id,
        suggested_answer,
        explanation,
        status,
        pairs,
        warnings,
    })
}

fn strip_markdown_json_fence(s: &str) -> &str {
    let s = s.trim();
    if let Some(fence_start) = s.find("```") {
        let after = &s[fence_start + 3..];
        let body = if let Some(nl) = after.find('\n') {
            &after[nl + 1..]
        } else {
            after
        };
        if let Some(fence_end) = body.rfind("```") {
            return body[..fence_end].trim();
        }
        return body.trim();
    }
    s
}

fn remove_trailing_commas(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            let ch = input[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'}' || bytes[j] == b']') {
                i += 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn resolve_question_index_for_item(
    raw_qid: &str,
    batch: &[Question],
    exact_id_to_pos: &HashMap<&str, usize>,
) -> Option<usize> {
    let trimmed = raw_qid.trim();
    if let Some(&pos) = exact_id_to_pos.get(trimmed) {
        return Some(pos);
    }

    // Try stripping common prefixes like "#", "Q", "id:", "Câu "
    let stripped = trimmed
        .trim_start_matches('#')
        .trim_start_matches("id:")
        .trim_start_matches("ID:")
        .trim();
    if let Some(&pos) = exact_id_to_pos.get(stripped) {
        return Some(pos);
    }
    if let Some(pos) = batch
        .iter()
        .position(|q| q.id.eq_ignore_ascii_case(stripped))
    {
        return Some(pos);
    }

    // Fallback: explicit 1-based question number ("1", "Q1", "Câu 1", "Question 1")
    let lower = stripped.to_ascii_lowercase();
    let num_str = lower
        .strip_prefix("question")
        .or_else(|| lower.strip_prefix("câu"))
        .or_else(|| lower.strip_prefix("cau"))
        .or_else(|| lower.strip_prefix('q'))
        .unwrap_or(&lower)
        .trim()
        .trim_start_matches(['#', ':', '.', ' '])
        .trim();
    if !num_str.is_empty()
        && num_str.chars().all(|c| c.is_ascii_digit())
        && let Ok(one_based) = num_str.parse::<usize>()
        && one_based >= 1
    {
        if let Some(pos) = batch.iter().position(|q| q.index + 1 == one_based) {
            return Some(pos);
        }
        if one_based <= batch.len() {
            return Some(one_based - 1);
        }
    }

    None
}

fn normalize_match_text(s: &str) -> String {
    let trimmed = s
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '*' | '“' | '”' | '‘' | '’'));
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_end_matches(['.', '!', '?', ';', ','])
        .trim()
        .to_ascii_lowercase()
}

fn extract_leading_choice_label(raw: &str) -> Option<(String, String)> {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '*' | '`' | '"' | '\''));
    let lower = trimmed.to_lowercase();

    // Strip natural-language prefixes: "Option A", "Choice A", "Answer: A", "Đáp án: A", "Chọn A"
    for prefix in [
        "đáp án đúng là",
        "dap an dung la",
        "đáp án đúng",
        "dap an dung",
        "đáp án",
        "dap an",
        "chọn",
        "chon",
        "the correct answer is",
        "correct answer",
        "option",
        "choice",
        "answer",
    ] {
        if let Some(rest_lower) = lower.strip_prefix(prefix) {
            let rest = rest_lower
                .trim_start_matches([':', ' ', '-', '–', '—'])
                .trim();
            if let Some(found) = extract_leading_choice_label(rest) {
                return Some(found);
            }
        }
    }

    // "(A)" / "[A]" / "(A) text"
    if (lower.starts_with('(') || lower.starts_with('[')) && lower.len() >= 3 {
        let close = if lower.starts_with('(') { ')' } else { ']' };
        if let Some(pos) = lower.find(close)
            && pos == 2
        {
            let ch = lower.as_bytes()[1] as char;
            if ch.is_ascii_alphabetic() {
                let tail = lower[pos + 1..]
                    .trim_start_matches(['.', ':', '-', ' '])
                    .to_string();
                return Some((ch.to_ascii_uppercase().to_string(), tail));
            }
        }
    }

    // Single letter "A" or "A." / "A)" / "A:" / "A. text" / "A) text" / "A - text"
    let mut chars = lower.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let rest = chars.as_str();
    if rest.is_empty() || rest == "." || rest == ")" || rest == ":" {
        return Some((first.to_ascii_uppercase().to_string(), String::new()));
    }
    if let Some(after) = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") "))
        .or_else(|| rest.strip_prefix(": "))
        .or_else(|| rest.strip_prefix(" - "))
        .or_else(|| rest.strip_prefix(" – "))
    {
        return Some((
            first.to_ascii_uppercase().to_string(),
            after.trim().to_string(),
        ));
    }
    None
}

fn match_choice<'a>(choices: &'a [Choice], raw_ans: &str) -> Option<&'a Choice> {
    let ans_trim = raw_ans.trim();
    if ans_trim.is_empty() {
        return None;
    }

    // 1. Exact ID or exact label
    if let Some(c) = choices
        .iter()
        .find(|c| c.id.eq_ignore_ascii_case(ans_trim) || c.label.eq_ignore_ascii_case(ans_trim))
    {
        return Some(c);
    }

    // 2. Normalized text match (checked BEFORE label prefix so e.g. "A.M." matches "A.M.")
    let norm_ans = normalize_match_text(ans_trim);
    if !norm_ans.is_empty()
        && let Some(c) = choices.iter().find(|c| {
            normalize_match_text(&c.content.as_clean_text()) == norm_ans
                || normalize_match_text(&c.content.as_plain_text()) == norm_ans
        })
    {
        return Some(c);
    }

    // 3. Leading label ("A.", "(B)", "Option C", "Đáp án: D", "B. text")
    if let Some((lbl, tail)) = extract_leading_choice_label(ans_trim) {
        if !tail.is_empty() {
            let norm_tail = normalize_match_text(&tail);
            if !norm_tail.is_empty()
                && let Some(by_tail) = choices.iter().find(|c| {
                    normalize_match_text(&c.content.as_clean_text()) == norm_tail
                        || normalize_match_text(&c.content.as_plain_text()) == norm_tail
                })
            {
                return Some(by_tail);
            }
        }
        if let Some(by_lbl) = choices.iter().find(|c| c.label.eq_ignore_ascii_case(&lbl)) {
            return Some(by_lbl);
        }
    }

    // 4. Unique substring containment match for longer descriptive answers
    if norm_ans.len() >= 6 {
        let mut hits = choices.iter().filter(|c| {
            let c_norm = normalize_match_text(&c.content.as_clean_text());
            !c_norm.is_empty() && (c_norm.contains(&norm_ans) || norm_ans.contains(&c_norm))
        });
        if let Some(first) = hits.next()
            && hits.next().is_none()
        {
            return Some(first);
        }
    }

    None
}

fn normalize_true_false(raw: &str) -> Option<&'static str> {
    match normalize_match_text(raw).as_str() {
        "true" | "t" | "đúng" | "dung" | "yes" | "y" | "1" => Some("True"),
        "false" | "f" | "sai" | "no" | "n" | "0" => Some("False"),
        _ => None,
    }
}

fn check_sentence_sort_tile_coverage(choices: &[Choice], sentence: &str) -> Vec<String> {
    let sentence_lower = sentence.to_ascii_lowercase();
    let mut missing = Vec::new();
    for tile in choices {
        let clean = tile.content.as_clean_text();
        let trimmed = clean.trim();
        if trimmed.is_empty() || !trimmed.chars().any(|c| c.is_alphanumeric()) {
            continue;
        }
        let tile_lower = trimmed.to_ascii_lowercase();
        if !sentence_lower.contains(&tile_lower) {
            missing.push(trimmed.to_string());
        }
    }
    missing
}

pub fn validate_batch_answers(
    batch: &[Question],
    parsed: &ParsedAnswerSet,
    mode: AnalysisMode,
) -> (Vec<ValidatedAnswerItem>, bool) {
    validate_batch_answers_for_game(batch, parsed, mode, None)
}

pub fn validate_batch_answers_for_game(
    batch: &[Question],
    parsed: &ParsedAnswerSet,
    mode: AnalysisMode,
    game_type: Option<i64>,
) -> (Vec<ValidatedAnswerItem>, bool) {
    let exact_id_to_pos: HashMap<&str, usize> = batch
        .iter()
        .enumerate()
        .map(|(pos, q)| (q.id.as_str(), pos))
        .collect();

    let mut by_pos: HashMap<usize, Vec<&RawAnswerItem>> = HashMap::new();
    let mut unmatched_items: Vec<&RawAnswerItem> = Vec::new();

    for item in &parsed.items {
        if let Some(pos) =
            resolve_question_index_for_item(&item.question_id, batch, &exact_id_to_pos)
        {
            by_pos.entry(pos).or_default().push(item);
        } else {
            unmatched_items.push(item);
        }
    }

    // Safe positional fallback ONLY when ALL items failed ID matching and counts match batch size.
    let mut positional_fallback_used = false;
    if by_pos.is_empty() && unmatched_items.len() == batch.len() && !batch.is_empty() {
        for (pos, item) in unmatched_items.drain(..).enumerate() {
            by_pos.entry(pos).or_default().push(item);
        }
        positional_fallback_used = true;
    }

    let unknown_count = unmatched_items.len();
    let mut out = Vec::with_capacity(batch.len());
    let mut needs_review = unknown_count > 0 || positional_fallback_used;

    for (pos, q) in batch.iter().enumerate() {
        let Some(entries) = by_pos.get(&pos) else {
            needs_review = true;
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: None,
                suggested_answer_display: None,
                explanation: String::new(),
                validation_status: ValidationStatus::Missing,
                pairs: Vec::new(),
                warnings: vec!["Model không trả về kết quả cho câu hỏi này.".to_string()],
                reviewed: false,
            });
            continue;
        };

        if entries.len() > 1 {
            needs_review = true;
            let first = entries[0];
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: None,
                suggested_answer_display: first.suggested_answer.clone(),
                explanation: first.explanation.clone().unwrap_or_default(),
                validation_status: ValidationStatus::Duplicate,
                pairs: first.pairs.clone(),
                warnings: vec![format!(
                    "Model trả về {} kết quả trùng cho cùng question_id.",
                    entries.len()
                )],
                reviewed: false,
            });
            continue;
        }

        let item = entries[0];
        let mut warnings = item.warnings.clone();
        if positional_fallback_used {
            warnings.push("ID tự khớp theo thứ tự câu hỏi — hãy đối chiếu lại.".to_string());
        }
        let explanation = item
            .explanation
            .clone()
            .unwrap_or_default()
            .trim()
            .to_string();
        if matches!(mode, AnalysisMode::Explain | AnalysisMode::DeepReview)
            && explanation.is_empty()
        {
            warnings.push("Thiếu phần giải thích cho chế độ đã chọn.".to_string());
        }

        let raw_ans = item.suggested_answer.as_deref().unwrap_or("").trim();
        let pairs = if !item.pairs.is_empty() {
            item.pairs.clone()
        } else {
            parse_matching_pairs(raw_ans)
        };

        let q_mode = q.detect_mode(game_type);
        let treat_as_choice = !q.choices.is_empty()
            && matches!(
                q_mode,
                QuestionMode::MultipleChoice | QuestionMode::TrueFalse
            );

        let is_flagged_uncertain = item.status.as_deref().is_some_and(|s| {
            s.eq_ignore_ascii_case("ambiguous") || s.eq_ignore_ascii_case("unanswerable")
        });
        if is_flagged_uncertain {
            needs_review = true;
            let matched = if treat_as_choice {
                match_choice(&q.choices, raw_ans)
            } else {
                None
            };
            let display = if let Some(choice) = matched {
                Some(format!("{}. {}", choice.label, choice.display_text()))
            } else if !raw_ans.is_empty() {
                Some(raw_ans.to_string())
            } else {
                None
            };
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: matched.map(|c| c.id.clone()),
                suggested_answer_display: display,
                explanation,
                validation_status: ValidationStatus::Ambiguous,
                pairs,
                warnings,
                reviewed: false,
            });
            continue;
        }

        if q_mode == QuestionMode::SentenceSort {
            if raw_ans.is_empty() {
                needs_review = true;
                warnings.push("Đáp án sắp xếp câu bị rỗng.".to_string());
                out.push(ValidatedAnswerItem {
                    question_id: q.id.clone(),
                    question_index: q.index,
                    suggested_choice_id: None,
                    suggested_answer_display: None,
                    explanation,
                    validation_status: ValidationStatus::Missing,
                    pairs,
                    warnings,
                    reviewed: false,
                });
                continue;
            }
            // Catch models that mistakenly answered "A" instead of arranging the word tiles
            let looks_like_accidental_letter = q.choices.len() >= 3
                && raw_ans.len() <= 2
                && raw_ans.chars().all(|c| c.is_ascii_alphabetic());
            if looks_like_accidental_letter {
                needs_review = true;
                warnings.push(
                    "Câu sắp xếp cần câu hoàn chỉnh từ các thẻ từ, không phải chữ cái lựa chọn."
                        .to_string(),
                );
                out.push(ValidatedAnswerItem {
                    question_id: q.id.clone(),
                    question_index: q.index,
                    suggested_choice_id: None,
                    suggested_answer_display: Some(raw_ans.to_string()),
                    explanation,
                    validation_status: ValidationStatus::Invalid,
                    pairs,
                    warnings,
                    reviewed: false,
                });
                continue;
            }
            if !q.choices.is_empty() {
                let missing_tiles = check_sentence_sort_tile_coverage(&q.choices, raw_ans);
                if !missing_tiles.is_empty() {
                    warnings.push(format!(
                        "Kiểm tra lại thẻ từ chưa thấy trong câu: {}",
                        missing_tiles.join(", ")
                    ));
                }
            }
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: None,
                suggested_answer_display: Some(raw_ans.to_string()),
                explanation,
                validation_status: if positional_fallback_used {
                    ValidationStatus::Ambiguous
                } else {
                    ValidationStatus::Valid
                },
                pairs,
                warnings,
                reviewed: false,
            });
            continue;
        }

        if !treat_as_choice {
            let formatted_ans = if !pairs.is_empty()
                && (q_mode == QuestionMode::MatchingPairs || raw_ans.is_empty())
            {
                Some(
                    pairs
                        .iter()
                        .map(|p| format!("{} → {}", p.left, p.right))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            } else if q_mode == QuestionMode::TrueFalse
                && let Some(tf) = normalize_true_false(raw_ans)
            {
                Some(tf.to_string())
            } else if !raw_ans.is_empty() {
                Some(raw_ans.to_string())
            } else {
                None
            };
            let valid = formatted_ans.is_some();
            if !valid {
                needs_review = true;
                warnings.push("Đáp án gợi ý bị rỗng.".to_string());
            }
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: None,
                suggested_answer_display: formatted_ans,
                explanation,
                validation_status: if valid {
                    if positional_fallback_used {
                        ValidationStatus::Ambiguous
                    } else {
                        ValidationStatus::Valid
                    }
                } else {
                    ValidationStatus::Missing
                },
                pairs,
                warnings,
                reviewed: false,
            });
            continue;
        }

        let matched_choice = match_choice(&q.choices, raw_ans).or_else(|| {
            if q_mode == QuestionMode::TrueFalse
                && let Some(tf) = normalize_true_false(raw_ans)
            {
                match_choice(&q.choices, tf)
            } else {
                None
            }
        });

        match matched_choice {
            Some(choice) => {
                out.push(ValidatedAnswerItem {
                    question_id: q.id.clone(),
                    question_index: q.index,
                    suggested_choice_id: Some(choice.id.clone()),
                    suggested_answer_display: Some(format!(
                        "{}. {}",
                        choice.label,
                        choice.display_text()
                    )),
                    explanation,
                    validation_status: if positional_fallback_used {
                        ValidationStatus::Ambiguous
                    } else {
                        ValidationStatus::Valid
                    },
                    pairs,
                    warnings,
                    reviewed: false,
                });
            }
            None => {
                needs_review = true;
                warnings.push(format!(
                    "Đáp án `{raw_ans}` không khớp lựa chọn nào của câu hỏi."
                ));
                out.push(ValidatedAnswerItem {
                    question_id: q.id.clone(),
                    question_index: q.index,
                    suggested_choice_id: None,
                    suggested_answer_display: if raw_ans.is_empty() {
                        None
                    } else {
                        Some(raw_ans.to_string())
                    },
                    explanation,
                    validation_status: ValidationStatus::Invalid,
                    pairs,
                    warnings,
                    reviewed: false,
                });
            }
        }
    }

    (out, needs_review)
}

/// Incrementally extracts completed `RawAnswerItem` objects from a streamed or truncated JSON prefix
/// so partial answers appear immediately before the full LLM response completes (and survive truncation).
pub fn extract_completed_items_from_stream_prefix(
    acc: &str,
    seen_ids: &mut HashSet<String>,
) -> Vec<RawAnswerItem> {
    let arr_start = if let Some(key_pos) =
        ["\"items\"", "\"answers\"", "\"results\"", "\"questions\""]
            .iter()
            .filter_map(|k| acc.find(k))
            .min()
    {
        let Some(rel_arr) = acc[key_pos..].find('[') else {
            return Vec::new();
        };
        key_pos + rel_arr + 1
    } else if let Some(top_arr) = acc.find('[') {
        top_arr + 1
    } else {
        return Vec::new();
    };

    let bytes = acc.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut obj_start: Option<usize> = None;
    let mut out = Vec::new();

    for (idx, &b) in bytes.iter().enumerate().skip(arr_start) {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    obj_start = Some(idx);
                }
                depth += 1;
            }
            b'}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0
                        && let Some(start) = obj_start.take()
                    {
                        let slice = &acc[start..=idx];
                        let parsed_val = serde_json::from_str::<Value>(slice).or_else(|_| {
                            serde_json::from_str::<Value>(&remove_trailing_commas(slice))
                        });
                        if let Ok(val) = parsed_val
                            && let Some(item) = parse_raw_item_from_value(&val)
                            && seen_ids.insert(item.question_id.clone())
                        {
                            out.push(item);
                        }
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
    }
    out
}

pub struct RunAnalysisParams {
    pub job_id: Uuid,
    pub exam: ExamSnapshot,
    pub profile: ProviderProfile,
    pub mode: AnalysisMode,
    pub max_batch_chars: usize,
    pub max_parallel_batches: usize,
    pub history_limit: usize,
    pub repair_malformed: bool,
    pub partial_tx: Option<mpsc::UnboundedSender<Vec<ValidatedAnswerItem>>>,
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_analysis_job(
    params: RunAnalysisParams,
    router: Arc<ProviderRouter>,
    secrets: Arc<dyn SecretStore>,
    storage: StorageHandle,
    logs: RedactedLogStore,
    events: broadcast::Sender<AppEvent>,
    cancel: CancellationToken,
) -> Result<AnalysisResultRecord, GenioError> {
    let started_at = Utc::now();
    let timer = Instant::now();
    let job_id_str = params.job_id.to_string();

    let job = AnalysisJob {
        id: params.job_id,
        exam_id: params.exam.id,
        provider_profile_id: params.profile.id.clone(),
        mode: params.mode,
        state: JobState::Queued,
        created_at: started_at,
        started_at: Some(started_at),
        finished_at: None,
        error_code: None,
        error_message: None,
    };
    storage.save_job(job).await?;

    let _ = storage
        .update_job_state(
            params.job_id,
            JobState::Sending,
            Some(started_at),
            None,
            None,
            None,
        )
        .await;

    let shared_context = params.exam.shared_context_text();
    let exam_instruction = params.exam.instruction.clone();
    let game_type = params.exam.game_type;

    let batches = build_batches(&params.exam.questions, params.max_batch_chars.max(2000));
    let total_batches = batches.len().max(1);
    let concurrency = params.max_parallel_batches.clamp(1, 4);
    let batch_sem = Arc::new(tokio::sync::Semaphore::new(concurrency));
    let media_cache = MediaFetchCache::new();

    let _ = events.send(AppEvent::JobProgress(JobProgress {
        job_id: params.job_id,
        state: JobState::Sending,
        completed_batches: 0,
        total_batches,
        message: format!("Đang giải {total_batches} batch (luồng song song={concurrency})..."),
    }));

    let mut join_set = tokio::task::JoinSet::new();
    for (b_idx, batch) in batches.into_iter().enumerate() {
        let sem = batch_sem.clone();
        let router = router.clone();
        let secrets = secrets.clone();
        let storage = storage.clone();
        let logs = logs.clone();
        let cancel = cancel.clone();
        let profile = params.profile.clone();
        let mode = params.mode;
        let repair_malformed = params.repair_malformed;
        let partial_tx = params.partial_tx.clone();
        let job_id = params.job_id;
        let job_id_s = job_id_str.clone();
        let shared_ctx_b = shared_context.clone();
        let instruction_b = exam_instruction.clone();
        let media_cache_b = media_cache.clone();

        join_set.spawn(async move {
            let _permit = sem.acquire_owned().await.map_err(|_| GenioError::Provider {
                code: "SEM_CLOSED".to_string(),
                user_message: "Hàng đợi batch đã đóng.".to_string(),
                technical_detail: "semaphore closed".to_string(),
                retryable: false,
            })?;

            if cancel.is_cancelled() {
                return Err(GenioError::Provider {
                    code: "CANCELLED".to_string(),
                    user_message: "Đã hủy phân tích.".to_string(),
                    technical_detail: "cancelled".to_string(),
                    retryable: false,
                });
            }

            let mut req = build_prompt_request_with_context(
                &batch,
                mode,
                profile.send_raw_media,
                shared_ctx_b.as_deref(),
                instruction_b.as_deref(),
                game_type,
            );
            if profile.kind == ProviderKind::GeminiNative
                && batch.iter().any(Question::has_multimodal_media)
            {
                let attachments =
                    fetch_batch_media_attachments(&batch, &media_cache_b, &cancel).await;
                if !attachments.is_empty() {
                    logs.push(
                        LogLevel::Info,
                        "AI",
                        Some(job_id_s.clone()),
                        &format!(
                            "Batch {b_idx}: attached {} audio/image media clip(s) for Gemini multimodal solving",
                            attachments.len()
                        ),
                    );
                    req.media_attachments = attachments;
                }
            }
            let (prog_tx, mut prog_rx) = mpsc::channel::<ProviderProgress>(32);

            let stream_task = partial_tx.clone().map(|ptx| {
                let batch_for_stream = batch.clone();
                tokio::spawn(async move {
                    let mut acc = String::new();
                    let mut seen_ids = HashSet::new();
                    let exact_map: HashMap<&str, usize> = batch_for_stream
                        .iter()
                        .enumerate()
                        .map(|(i, q)| (q.id.as_str(), i))
                        .collect();
                    while let Some(prog) = prog_rx.recv().await {
                        if let Some(delta) = prog.text_delta {
                            acc.push_str(&delta);
                            let raw_items =
                                extract_completed_items_from_stream_prefix(&acc, &mut seen_ids);
                            if !raw_items.is_empty() {
                                let normalized_raw: Vec<RawAnswerItem> = raw_items
                                    .into_iter()
                                    .filter_map(|mut r| {
                                        let pos = resolve_question_index_for_item(
                                            &r.question_id,
                                            &batch_for_stream,
                                            &exact_map,
                                        )?;
                                        r.question_id = batch_for_stream[pos].id.clone();
                                        Some(r)
                                    })
                                    .collect();
                                let matched_qs: Vec<Question> = normalized_raw
                                    .iter()
                                    .filter_map(|r| {
                                        batch_for_stream
                                            .iter()
                                            .find(|q| q.id == r.question_id)
                                            .cloned()
                                    })
                                    .collect();
                                if !matched_qs.is_empty() {
                                    let parsed_part = ParsedAnswerSet {
                                        schema_version: 1,
                                        items: normalized_raw,
                                    };
                                    let (val_items, _) = validate_batch_answers_for_game(
                                        &matched_qs,
                                        &parsed_part,
                                        mode,
                                        game_type,
                                    );
                                    let _ = ptx.send(val_items);
                                }
                            }
                        }
                    }
                })
            });

            let batch_timer = Instant::now();
            let resp = router
                .generate(&profile, &secrets, req, cancel.clone(), prog_tx)
                .await?;
            if let Some(st) = stream_task {
                let _ = st.await;
            }

            let mut attempt_count = 1u32;
            let parsed = match parse_model_answer_set(&resp.text) {
                Ok(p) => Ok(p),
                Err(parse_err) => {
                    let preview: String = redact_text(&resp.text).chars().take(180).collect();
                    logs.push(
                        LogLevel::Warn,
                        "AI",
                        Some(job_id_s.clone()),
                        &format!(
                            "Batch {b_idx} parse error (len={}, repair={repair_malformed}): {preview}",
                            resp.text.len()
                        ),
                    );
                    if repair_malformed {
                        attempt_count = 2;
                        let repair_req = ProviderRequest {
                            system_prompt: "Convert the user text into STRICT valid JSON matching the schema: {\"schema_version\":1,\"items\":[{\"question_id\":\"<id>\",\"suggested_answer\":\"<answer>\",\"explanation\":\"<short text>\",\"status\":\"answered\",\"warnings\":[]}]}".to_string(),
                            user_prompt: resp.text.clone(),
                            questions_json: "[]".to_string(),
                            expect_json: true,
                            response_schema_json: Some(answer_response_schema_json()),
                            media_attachments: Vec::new(),
                        };
                        let (ptx, _prx) = mpsc::channel(4);
                        match router
                            .generate(&profile, &secrets, repair_req, cancel.clone(), ptx)
                            .await
                            .and_then(|r2| parse_model_answer_set(&r2.text))
                        {
                            Ok(repaired) => Ok(repaired),
                            Err(_) => Err(parse_err),
                        }
                    } else {
                        Err(parse_err)
                    }
                }
            };

            let (mut validated, mut batch_needs_review) = match parsed {
                Ok(p) => validate_batch_answers_for_game(&batch, &p, mode, game_type),
                Err(parse_err) => {
                    let d = parse_err.details();
                    let items = batch
                        .iter()
                        .map(|q| ValidatedAnswerItem {
                            question_id: q.id.clone(),
                            question_index: q.index,
                            suggested_choice_id: None,
                            suggested_answer_display: None,
                            explanation: String::new(),
                            validation_status: ValidationStatus::Invalid,
                            pairs: Vec::new(),
                            warnings: vec![d.user_message.clone()],
                            reviewed: false,
                        })
                        .collect();
                    (items, true)
                }
            };

            // Targeted auto-recovery retry: if any question was skipped or failed validation,
            // re-solve ONLY the failed subset once (reusing cached media) and merge valid answers.
            if repair_malformed && !cancel.is_cancelled() {
                let failed_ids: HashSet<String> = validated
                    .iter()
                    .filter(|v| {
                        matches!(
                            v.validation_status,
                            ValidationStatus::Missing
                                | ValidationStatus::Invalid
                                | ValidationStatus::Duplicate
                        )
                    })
                    .map(|v| v.question_id.clone())
                    .collect();
                if !failed_ids.is_empty() {
                    let failed_qs: Vec<Question> = batch
                        .iter()
                        .filter(|q| failed_ids.contains(&q.id))
                        .cloned()
                        .collect();
                    if !failed_qs.is_empty() {
                        attempt_count = attempt_count.saturating_add(1);
                        let mut retry_req = build_prompt_request_with_context(
                            &failed_qs,
                            mode,
                            profile.send_raw_media,
                            shared_ctx_b.as_deref(),
                            instruction_b.as_deref(),
                            game_type,
                        );
                        retry_req.user_prompt.push_str(
                            "\n\nIMPORTANT RETRY: The previous response missed or returned an invalid format for these exact question_id(s). Return strictly ONE valid item per question_id following its `mode` (for `sentence_sort`, output the complete arranged sentence from `word_tiles`, never a single letter; for `multiple_choice`, output the exact letter A/B/C/D).",
                        );
                        if profile.kind == ProviderKind::GeminiNative
                            && failed_qs.iter().any(Question::has_multimodal_media)
                        {
                            retry_req.media_attachments = fetch_batch_media_attachments(
                                &failed_qs,
                                &media_cache_b,
                                &cancel,
                            )
                            .await;
                        }
                        let (rtx, _rrx) = mpsc::channel(4);
                        if let Ok(retry_resp) = router
                            .generate(&profile, &secrets, retry_req, cancel.clone(), rtx)
                            .await
                            && let Ok(retry_parsed) = parse_model_answer_set(&retry_resp.text)
                        {
                            let (recovered_items, _) = validate_batch_answers_for_game(
                                &failed_qs,
                                &retry_parsed,
                                mode,
                                game_type,
                            );
                            let mut recovered_count = 0usize;
                            for rec in recovered_items {
                                if matches!(
                                    rec.validation_status,
                                    ValidationStatus::Valid | ValidationStatus::Ambiguous
                                ) && let Some(slot) = validated
                                    .iter_mut()
                                    .find(|v| v.question_id == rec.question_id)
                                {
                                    *slot = rec;
                                    recovered_count += 1;
                                }
                            }
                            if recovered_count > 0 {
                                logs.push(
                                    LogLevel::Info,
                                    "AI",
                                    Some(job_id_s.clone()),
                                    &format!(
                                        "Batch {b_idx}: auto-recovered {recovered_count}/{} failed question(s) on targeted retry",
                                        failed_qs.len()
                                    ),
                                );
                                batch_needs_review = validated
                                    .iter()
                                    .any(|v| v.validation_status != ValidationStatus::Valid);
                            }
                        }
                    }
                }
            }

            if let Some(ref ptx) = partial_tx {
                let _ = ptx.send(validated.clone());
            }

            let _ = storage
                .save_batch(AnalysisBatchRecord {
                    job_id,
                    batch_index: b_idx,
                    state: if batch_needs_review {
                        JobState::NeedsReview
                    } else {
                        JobState::Completed
                    },
                    attempt_count,
                    duration_ms: Some(batch_timer.elapsed().as_millis() as u64),
                })
                .await;

            Ok::<_, GenioError>((b_idx, validated, batch_needs_review))
        });
    }

    let mut completed_batches = 0usize;
    let mut batch_results: Vec<(usize, Vec<ValidatedAnswerItem>, bool)> =
        Vec::with_capacity(total_batches);

    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok((b_idx, items, nr))) => {
                completed_batches += 1;
                batch_results.push((b_idx, items, nr));
                let _ = events.send(AppEvent::JobProgress(JobProgress {
                    job_id: params.job_id,
                    state: JobState::Sending,
                    completed_batches,
                    total_batches,
                    message: format!("Đã xong {completed_batches}/{total_batches} batch"),
                }));
            }
            Ok(Err(e)) => {
                join_set.abort_all();
                let d = e.details();
                let final_state = if d.code == "CANCELLED" {
                    JobState::Cancelled
                } else {
                    JobState::Failed
                };
                let _ = storage
                    .update_job_state(
                        params.job_id,
                        final_state,
                        None,
                        Some(Utc::now()),
                        Some(d.code.clone()),
                        Some(d.user_message.clone()),
                    )
                    .await;
                logs.push(
                    LogLevel::Error,
                    "AI",
                    Some(job_id_str.clone()),
                    &format!("{}: {}", d.code, d.technical_detail),
                );
                let _ = events.send(AppEvent::JobFailed(JobFailureSummary {
                    job_id: params.job_id,
                    error_code: d.code,
                    safe_message: d.user_message,
                    action: d.action,
                }));
                return Err(e);
            }
            Err(join_err) => {
                join_set.abort_all();
                return Err(GenioError::Provider {
                    code: "BATCH_PANIC".to_string(),
                    user_message: "Lỗi thực thi song song khi phân tích.".to_string(),
                    technical_detail: join_err.to_string(),
                    retryable: false,
                });
            }
        }
    }

    let _ = storage
        .update_job_state(
            params.job_id,
            JobState::ParsingOutput,
            None,
            None,
            None,
            None,
        )
        .await;

    batch_results.sort_by_key(|(idx, _, _)| *idx);
    let mut all_items = Vec::with_capacity(params.exam.questions.len());
    let mut any_needs_review = false;
    for (_, items, nr) in batch_results {
        if nr {
            any_needs_review = true;
        }
        all_items.extend(items);
    }

    let duration_ms = timer.elapsed().as_millis() as u64;
    let valid_count = all_items
        .iter()
        .filter(|i| i.validation_status == ValidationStatus::Valid)
        .count();
    let needs_review_count = all_items.len().saturating_sub(valid_count);

    let record = AnalysisResultRecord {
        job_id: params.job_id,
        exam_id: params.exam.id,
        exam_title: params.exam.title.clone(),
        provider_profile_id: params.profile.id.clone(),
        provider_name: params.profile.name.clone(),
        model: params.profile.model.clone(),
        mode: params.mode,
        created_at: Utc::now(),
        duration_ms,
        items: all_items,
        needs_review: any_needs_review,
    };

    storage
        .save_result(record.clone(), params.history_limit)
        .await?;

    let summary = ResultSummary {
        job_id: params.job_id,
        exam_id: params.exam.id,
        total_questions: record.items.len(),
        valid_count,
        needs_review_count,
        duration_ms,
    };

    if any_needs_review {
        let _ = events.send(AppEvent::JobNeedsReview(summary));
    } else {
        let _ = events.send(AppEvent::JobCompleted(summary));
    }

    logs.push(
        LogLevel::Info,
        "AI",
        Some(job_id_str),
        &format!(
            "Analysis finished: valid={}/{} duration={}ms",
            valid_count,
            record.items.len(),
            duration_ms
        ),
    );

    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use genio_domain::{ContentBlock, SafeMetadata};

    fn sample_questions() -> Vec<Question> {
        vec![
            Question {
                id: "9001".into(),
                index: 0,
                kind: None,
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("Capital of France?".into()),
                media: vec![],
                choices: vec![
                    Choice {
                        id: "A".into(),
                        label: "A".into(),
                        content: ContentBlock::PlainText("London".into()),
                    },
                    Choice {
                        id: "B".into(),
                        label: "B".into(),
                        content: ContentBlock::PlainText("Paris".into()),
                    },
                ],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            },
            Question {
                id: "9002".into(),
                index: 1,
                kind: None,
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("2 + 2 = ?".into()),
                media: vec![],
                choices: vec![
                    Choice {
                        id: "A".into(),
                        label: "A".into(),
                        content: ContentBlock::PlainText("3".into()),
                    },
                    Choice {
                        id: "B".into(),
                        label: "B".into(),
                        content: ContentBlock::PlainText("4".into()),
                    },
                ],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            },
        ]
    }

    #[test]
    fn validates_good_missing_duplicate_and_invalid_answers() {
        let qs = sample_questions();
        let raw = r#"```json
        {
          "schema_version": 1,
          "items": [
            { "question_id": "9001", "suggested_answer": "B", "explanation": "Paris is the capital.", "status": "answered", "warnings": [] },
            { "question_id": "UNKNOWN_999", "suggested_answer": "A", "explanation": "bad", "status": "answered" }
          ]
        }
        ```"#;
        let parsed = parse_model_answer_set(raw).unwrap();
        let (validated, needs_review) = validate_batch_answers(&qs, &parsed, AnalysisMode::Explain);
        assert!(needs_review);
        assert_eq!(validated[0].validation_status, ValidationStatus::Valid);
        assert_eq!(validated[1].validation_status, ValidationStatus::Missing);

        // Invalid choice & duplicate ID
        let raw_bad_choice = r#"{"schema_version":1,"items":[
            {"question_id":"9001","suggested_answer":"Z","explanation":"no"},
            {"question_id":"9002","suggested_answer":"B","explanation":"ok"},
            {"question_id":"9002","suggested_answer":"A","explanation":"dup"}
        ]}"#;
        let parsed2 = parse_model_answer_set(raw_bad_choice).unwrap();
        let (v2, nr2) = validate_batch_answers(&qs, &parsed2, AnalysisMode::Explain);
        assert!(nr2);
        assert_eq!(v2[0].validation_status, ValidationStatus::Invalid);
        assert_eq!(v2[1].validation_status, ValidationStatus::Duplicate);
    }

    #[test]
    fn tolerates_real_world_llm_json_quirks_and_truncation() {
        let qs = sample_questions();

        // Missing schema_version, numeric question_id, null pairs, string warnings, trailing comma
        let quirky = r#"{
            "answers": [
                {"id": 9001, "answer": "Đáp án: B", "reason": "Thủ đô Pháp là Paris.", "pairs": null, "warnings": "minor note",},
                {"questionId": "2", "correct_answer": "(B) 4.", "explanation": "2+2=4", "warnings": null}
            ],
        }"#;
        let parsed = parse_model_answer_set(quirky).unwrap();
        assert_eq!(parsed.items.len(), 2);
        let (validated, needs_review) = validate_batch_answers(&qs, &parsed, AnalysisMode::Explain);
        assert!(!needs_review);
        assert_eq!(validated[0].validation_status, ValidationStatus::Valid);
        assert_eq!(
            validated[0].suggested_answer_display.as_deref(),
            Some("B. Paris")
        );
        assert_eq!(validated[1].validation_status, ValidationStatus::Valid);
        assert_eq!(
            validated[1].suggested_answer_display.as_deref(),
            Some("B. 4")
        );

        // Top-level array + truncated second item still salvages item 1!
        let truncated = r#"[{"question_id": 9001, "suggested_answer": "Paris.", "explanation": "OK"}, {"question_id": 9002, "suggested_ans"#;
        let salvaged = parse_model_answer_set(truncated).unwrap();
        assert_eq!(salvaged.items.len(), 1);
        assert_eq!(salvaged.items[0].question_id, "9001");
        let (v_salvaged, nr_salvaged) =
            validate_batch_answers(&qs, &salvaged, AnalysisMode::QuickAnswer);
        assert!(nr_salvaged);
        assert_eq!(v_salvaged[0].validation_status, ValidationStatus::Valid);
        assert_eq!(v_salvaged[1].validation_status, ValidationStatus::Missing);
    }

    #[test]
    fn choice_matching_prefers_exact_text_over_ambiguous_prefix_and_embeds_shared_passage() {
        let qs = vec![Question {
            id: "1573058".into(),
            index: 0,
            kind: Some("10".into()),
            format: Some(9),
            description: None,
            prompt: ContentBlock::PlainText("What time does school start?".into()),
            media: vec![],
            choices: vec![
                Choice {
                    id: "101".into(),
                    label: "A".into(),
                    content: ContentBlock::PlainText("7:00 P.M.".into()),
                },
                Choice {
                    id: "102".into(),
                    label: "B".into(),
                    content: ContentBlock::PlainText("A.M.".into()),
                },
            ],
            points: Some(10.0),
            source_metadata: SafeMetadata::default(),
        }];

        // "A.M." must match choice B ("A.M."), NOT choice A via "A." prefix!
        let parsed = parse_model_answer_set(
            r#"{"items":[{"question_id":"1573058","suggested_answer":"A.M.","explanation":"Buổi sáng"}]}"#,
        )
        .unwrap();
        let (validated, nr) = validate_batch_answers(&qs, &parsed, AnalysisMode::QuickAnswer);
        assert!(!nr);
        assert_eq!(validated[0].suggested_choice_id.as_deref(), Some("102"));

        let req = build_prompt_request_with_context(
            &qs,
            AnalysisMode::Explain,
            false,
            Some("Researchers recently gave 1,000 people a questionnaire..."),
            Some("Choose A, B, C or D."),
            Some(1),
        );
        assert!(req.user_prompt.contains("SHARED READING PASSAGE"));
        assert!(
            req.user_prompt
                .contains("Researchers recently gave 1,000 people")
        );
        assert!(req.response_schema_json.is_some());
    }

    #[test]
    fn batch_builder_splits_by_character_budget_and_max_questions() {
        let qs = sample_questions();
        let batches = build_batches(&qs, 10); // tiny budget forces 1 per batch
        assert_eq!(batches.len(), 2);

        let many: Vec<Question> = (0..32)
            .map(|i| Question {
                id: format!("q{i}"),
                index: i,
                kind: Some("10".into()),
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("Hi?".into()),
                media: vec![],
                choices: vec![],
                points: None,
                source_metadata: SafeMetadata::default(),
            })
            .collect();
        let capped = build_batches(&many, 200_000);
        assert_eq!(capped.len(), 3);
        assert_eq!(capped[0].len(), 15);
        assert_eq!(capped[1].len(), 15);
        assert_eq!(capped[2].len(), 2);
    }

    #[test]
    fn extracts_matching_pairs_and_partial_stream_items() {
        let qs = vec![Question {
            id: "7001".into(),
            index: 0,
            kind: Some("7".into()),
            format: None,
            description: None,
            prompt: ContentBlock::PlainText("Match pairs".into()),
            media: vec![],
            choices: vec![],
            points: Some(10.0),
            source_metadata: SafeMetadata::default(),
        }];
        let mut seen = HashSet::new();
        let prefix = r#"{"schema_version":1,"items":[{"question_id":"7001","suggested_answer":"1. Apple -> Quả táo\n2. Book -> Sách","explanation":"Ghép nghĩa"},{"question_id":"7002","sugge"#;
        let extracted = extract_completed_items_from_stream_prefix(prefix, &mut seen);
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].question_id, "7001");

        let parsed = ParsedAnswerSet {
            schema_version: 1,
            items: extracted,
        };
        let (validated, nr) = validate_batch_answers(&qs, &parsed, AnalysisMode::QuickAnswer);
        assert!(!nr);
        assert_eq!(validated[0].pairs.len(), 2);
        assert_eq!(validated[0].pairs[0].left, "Apple");
        assert_eq!(validated[0].pairs[0].right, "Quả táo");
    }

    #[test]
    fn handles_thi_thu_sentence_sort_true_false_and_image_choices_accurately() {
        let qs = vec![
            Question {
                id: "5001".into(),
                index: 0,
                kind: Some("5".into()),
                format: None,
                description: None,
                prompt: ContentBlock::PlainText(String::new()),
                media: vec![],
                choices: vec![
                    Choice {
                        id: "1".into(),
                        label: "A".into(),
                        content: ContentBlock::PlainText("school".into()),
                    },
                    Choice {
                        id: "2".into(),
                        label: "B".into(),
                        content: ContentBlock::PlainText("I".into()),
                    },
                    Choice {
                        id: "3".into(),
                        label: "C".into(),
                        content: ContentBlock::PlainText("to".into()),
                    },
                    Choice {
                        id: "4".into(),
                        label: "D".into(),
                        content: ContentBlock::PlainText("go".into()),
                    },
                    Choice {
                        id: "5".into(),
                        label: "E".into(),
                        content: ContentBlock::PlainText(".".into()),
                    },
                ],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            },
            Question {
                id: "5002".into(),
                index: 1,
                kind: Some("1".into()),
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("The sky is blue.".into()),
                media: vec![],
                choices: vec![],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            },
            Question {
                id: "5003".into(),
                index: 2,
                kind: Some("10".into()),
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("Choose the matching picture.".into()),
                media: vec![],
                choices: vec![
                    Choice {
                        id: "10".into(),
                        label: "A".into(),
                        content: ContentBlock::Media(genio_domain::MediaReference {
                            kind: MediaKind::Image,
                            url: "https://cdn.ioe.vn/a.jpg".into(),
                            safe_scheme: true,
                        }),
                    },
                    Choice {
                        id: "11".into(),
                        label: "B".into(),
                        content: ContentBlock::Media(genio_domain::MediaReference {
                            kind: MediaKind::Image,
                            url: "https://cdn.ioe.vn/b.jpg".into(),
                            safe_scheme: true,
                        }),
                    },
                ],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            },
        ];

        // Prompt must send `word_tiles` (NOT `choices`) for sentence_sort
        let req = build_prompt_request_with_context(
            &qs,
            AnalysisMode::QuickAnswer,
            false,
            None,
            None,
            Some(15),
        );
        assert!(req.questions_json.contains("\"mode\":\"sentence_sort\""));
        assert!(req.questions_json.contains("\"word_tiles\""));
        assert!(req.questions_json.contains("Image choice B"));

        // Arranged sentence must validate as Valid (NOT rejected against choices!)
        let parsed = parse_model_answer_set(
            r#"{"schema_version":1,"items":[
                {"question_id":"5001","suggested_answer":"I go to school.","explanation":"Sắp xếp câu đúng"},
                {"question_id":"5002","suggested_answer":"Đúng","explanation":"Sự thật hiển nhiên"},
                {"question_id":"5003","suggested_answer":"B","explanation":"Hình B là quả táo"}
            ]}"#,
        )
        .unwrap();
        let (validated, nr) =
            validate_batch_answers_for_game(&qs, &parsed, AnalysisMode::QuickAnswer, Some(15));
        assert!(!nr);
        assert_eq!(validated[0].validation_status, ValidationStatus::Valid);
        assert_eq!(
            validated[0].suggested_answer_display.as_deref(),
            Some("I go to school.")
        );
        assert_eq!(validated[1].validation_status, ValidationStatus::Valid);
        assert_eq!(
            validated[1].suggested_answer_display.as_deref(),
            Some("True")
        );
        assert_eq!(validated[2].validation_status, ValidationStatus::Valid);
        assert_eq!(
            validated[2].suggested_answer_display.as_deref(),
            Some("B. [🖼 Hình B]")
        );

        // If model mistakenly outputs "A" for a 5-tile sentence_sort, mark Invalid so retry fixes it
        let bad_sort = parse_model_answer_set(
            r#"{"schema_version":1,"items":[{"question_id":"5001","suggested_answer":"A","explanation":"wrong"}]}"#,
        )
        .unwrap();
        let (v_bad, nr_bad) = validate_batch_answers_for_game(
            &qs[..1],
            &bad_sort,
            AnalysisMode::QuickAnswer,
            Some(15),
        );
        assert!(nr_bad);
        assert_eq!(v_bad[0].validation_status, ValidationStatus::Invalid);
    }

    #[tokio::test]
    async fn targeted_retry_automatically_recovers_missing_question() {
        use genio_domain::{AuthMode, CaptureSource};
        use genio_secrets::{InMemorySecretStore, SecretString};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = calls.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let c = calls_srv.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    let _ = stream.read(&mut buf).await;
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    let content = if n == 0 {
                        // First call intentionally omits question 9002
                        json!({
                            "schema_version": 1,
                            "items": [
                                { "question_id": "9001", "suggested_answer": "B", "explanation": "Paris", "status": "answered" }
                            ]
                        })
                    } else {
                        // Targeted retry call recovers question 9002
                        json!({
                            "schema_version": 1,
                            "items": [
                                { "question_id": "9002", "suggested_answer": "B", "explanation": "4", "status": "answered" }
                            ]
                        })
                    };
                    let body = json!({
                        "choices": [{ "message": { "content": content.to_string() } }]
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

        let tmp_db = std::env::temp_dir().join(format!("genio_ai_retry_{}.db", Uuid::new_v4()));
        let storage = StorageHandle::open(tmp_db.clone()).unwrap();
        let exam = ExamSnapshot {
            id: Uuid::new_v4(),
            source: CaptureSource::JsonImport,
            captured_at: Utc::now(),
            source_exam_id: Some("RETRY-1".into()),
            title: Some("Retry Test".into()),
            shared_context: None,
            shared_media: Vec::new(),
            game_type: Some(1),
            instruction: None,
            questions: sample_questions(),
            warnings: Vec::new(),
            payload_hash: "hash-retry-1".into(),
            schema_fingerprint: "fp".into(),
        };
        storage.save_exam_snapshot(exam.clone()).await.unwrap();

        let profile = ProviderProfile {
            id: "mock-retry".into(),
            name: "Mock Retry".into(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: format!("http://{addr}/v1"),
            path: "/chat/completions".into(),
            model: "m".into(),
            auth_mode: AuthMode::Bearer,
            secret_ref: Some("ref/retry".into()),
            allow_insecure_http: true,
            ..Default::default()
        };
        let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::new());
        secrets
            .set("ref/retry", SecretString::new("fake-key"))
            .unwrap();
        let router = Arc::new(ProviderRouter::new(5, 10).unwrap());
        let logs = RedactedLogStore::new(50);
        let (ev_tx, _ev_rx) = broadcast::channel(16);

        let record = execute_analysis_job(
            RunAnalysisParams {
                job_id: Uuid::new_v4(),
                exam,
                profile,
                mode: AnalysisMode::QuickAnswer,
                max_batch_chars: 24_000,
                max_parallel_batches: 1,
                history_limit: 50,
                repair_malformed: true,
                partial_tx: None,
            },
            router,
            secrets,
            storage.clone(),
            logs,
            ev_tx,
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!record.needs_review);
        assert_eq!(record.items.len(), 2);
        assert!(
            record
                .items
                .iter()
                .all(|i| i.validation_status == ValidationStatus::Valid)
        );
        assert_eq!(
            record.items[1].suggested_answer_display.as_deref(),
            Some("B. 4")
        );

        storage.shutdown().await;
        let _ = std::fs::remove_file(&tmp_db);
    }
}
