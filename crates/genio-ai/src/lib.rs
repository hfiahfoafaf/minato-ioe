use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use genio_domain::{
    AnalysisBatchRecord, AnalysisJob, AnalysisMode, AnalysisResultRecord, AppEvent, ExamSnapshot,
    GenioError, JobFailureSummary, JobProgress, JobState, ParsedAnswerSet, ProviderProfile,
    ProviderProgress, ProviderRequest, Question, RawAnswerItem, ResultSummary, ValidatedAnswerItem,
    ValidationStatus, parse_matching_pairs,
};
use genio_providers::ProviderRouter;
use genio_secrets::SecretStore;
use genio_storage::StorageHandle;
use genio_telemetry::{LogLevel, RedactedLogStore};
use serde_json::json;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub fn build_batches(questions: &[Question], max_batch_chars: usize) -> Vec<Vec<Question>> {
    let budget = max_batch_chars.max(1);
    let mut batches = Vec::new();
    let mut current = Vec::new();
    let mut current_chars = 0usize;

    for q in questions {
        let est = estimate_question_chars(q);
        if !current.is_empty() && current_chars + est > budget {
            batches.push(std::mem::take(&mut current));
            current_chars = 0;
        }
        current_chars += est;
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
    let mode_instruction = match mode {
        AnalysisMode::QuickAnswer => {
            "Mode: Quick Answer (FASTEST). Return the exact answer immediately with an ultra-short Vietnamese hint (<= 10 words) in explanation. If ambiguous, set status=\"ambiguous\"."
        }
        AnalysisMode::Explain => {
            "Mode: Explain. Provide the suggested answer and a concise, clear Vietnamese explanation."
        }
        AnalysisMode::DeepReview => {
            "Mode: Deep Review. Explain grammar/vocabulary/audio clues in Vietnamese and analyze distractors."
        }
    };

    let system_prompt = format!(
        "You are an educational study assistant for English (IOE) exams. {mode_instruction}\n\
         IOE question types: type=10 multiple choice (return label A/B/C/D; 【text】 marks underlined letters), \
         type=1 True/False, type=2 fill-in-the-blank ('*' or '___' marks blank; return exact missing word/letters), \
         type=3 arrange words/letters (return full ordered sentence), type=4..6 fix error/rewrite, \
         type=7 matching pairs (include \"pairs\":[{{\"left\":\"...\",\"right\":\"...\"}}] AND \"left -> right\" lines in suggested_answer), \
         type=8..9 word typing/listening.\n\
         Return STRICT JSON only:\n\
         {{\"schema_version\":1,\"items\":[{{\"question_id\":\"<id>\",\"suggested_answer\":\"<A/B/C/D or short answer>\",\"pairs\":[],\"explanation\":\"<short text>\",\"status\":\"answered\",\"warnings\":[]}}]}}"
    );

    let safe_questions: Vec<_> = batch
        .iter()
        .map(|q| {
            let mut obj = serde_json::Map::new();
            obj.insert("question_id".into(), json!(q.id));
            obj.insert("index".into(), json!(q.index + 1));
            if let Some(ref k) = q.kind {
                obj.insert("question_type".into(), json!(k));
            }
            if let Some(f) = q.format {
                obj.insert("exercise_format".into(), json!(f));
            }
            if let Some(ref d) = q.description {
                let txt = d.as_clean_text();
                if !txt.trim().is_empty() {
                    obj.insert("description".into(), json!(txt));
                }
            }
            obj.insert("prompt".into(), json!(q.prompt.as_clean_text()));
            if !q.choices.is_empty() {
                let choices: Vec<_> = q
                    .choices
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "label": c.label,
                            "text": c.content.as_clean_text(),
                        })
                    })
                    .collect();
                obj.insert("choices".into(), json!(choices));
            }
            if send_raw_media {
                let media_urls: Vec<_> = q
                    .media
                    .iter()
                    .filter(|m| m.safe_scheme)
                    .map(|m| m.url.clone())
                    .collect();
                if !media_urls.is_empty() {
                    obj.insert("media_urls".into(), json!(media_urls));
                }
            }
            serde_json::Value::Object(obj)
        })
        .collect();

    let questions_json =
        serde_json::to_string(&safe_questions).unwrap_or_else(|_| "[]".to_string());
    let user_prompt = format!("Analyze {} question(s):\n{}", batch.len(), questions_json);

    ProviderRequest {
        system_prompt,
        user_prompt,
        questions_json,
        expect_json: true,
    }
}

pub fn parse_model_answer_set(raw_text: &str) -> Result<ParsedAnswerSet, GenioError> {
    let trimmed = raw_text.trim();
    let json_slice = strip_markdown_json_fence(trimmed);

    if let Ok(parsed) = serde_json::from_str::<ParsedAnswerSet>(json_slice) {
        return Ok(parsed);
    }

    // Try finding outermost JSON object if wrapped in brief text
    if let (Some(start), Some(end)) = (json_slice.find('{'), json_slice.rfind('}'))
        && start < end
    {
        let candidate = &json_slice[start..=end];
        if let Ok(parsed) = serde_json::from_str::<ParsedAnswerSet>(candidate) {
            return Ok(parsed);
        }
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

fn strip_markdown_json_fence(s: &str) -> &str {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix("```json") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else if let Some(rest) = s.strip_prefix("```") {
        rest.trim().strip_suffix("```").unwrap_or(rest).trim()
    } else {
        s
    }
}

pub fn validate_batch_answers(
    batch: &[Question],
    parsed: &ParsedAnswerSet,
    mode: AnalysisMode,
) -> (Vec<ValidatedAnswerItem>, bool) {
    let mut by_id: HashMap<&str, Vec<&genio_domain::RawAnswerItem>> = HashMap::new();
    let expected_ids: HashSet<&str> = batch.iter().map(|q| q.id.as_str()).collect();
    let mut unknown_count = 0usize;

    for item in &parsed.items {
        let qid = item.question_id.trim();
        if expected_ids.contains(qid) {
            by_id.entry(qid).or_default().push(item);
        } else {
            unknown_count += 1;
        }
    }

    let mut out = Vec::with_capacity(batch.len());
    let mut needs_review = unknown_count > 0;

    for q in batch {
        let matches = by_id.get(q.id.as_str());
        let Some(entries) = matches else {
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

        if item
            .status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("ambiguous"))
        {
            needs_review = true;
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
                validation_status: ValidationStatus::Ambiguous,
                pairs,
                warnings,
                reviewed: false,
            });
            continue;
        }

        if q.choices.is_empty() {
            let formatted_pairs = if raw_ans.is_empty() && !pairs.is_empty() {
                Some(
                    pairs
                        .iter()
                        .map(|p| format!("{} → {}", p.left, p.right))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            } else if !raw_ans.is_empty() {
                Some(raw_ans.to_string())
            } else {
                None
            };
            let valid = formatted_pairs.is_some();
            if !valid {
                needs_review = true;
                warnings.push("Đáp án gợi ý bị rỗng.".to_string());
            }
            out.push(ValidatedAnswerItem {
                question_id: q.id.clone(),
                question_index: q.index,
                suggested_choice_id: None,
                suggested_answer_display: formatted_pairs,
                explanation,
                validation_status: if valid {
                    ValidationStatus::Valid
                } else {
                    ValidationStatus::Missing
                },
                pairs,
                warnings,
                reviewed: false,
            });
            continue;
        }

        // Map answer to an existing choice (by ID, label A/B/C..., "A.", "A. text", or exact text)
        let matched = q.choices.iter().find(|c| {
            let ans_trim = raw_ans.trim();
            let c_text = c.content.as_clean_text();
            let c_raw_text = c.content.as_plain_text();
            let c_trim = c_text.trim();
            let c_raw_trim = c_raw_text.trim();
            let lbl_lower = c.label.to_ascii_lowercase();
            let ans_lower = ans_trim.to_ascii_lowercase();
            c.id.eq_ignore_ascii_case(ans_trim)
                || c.label.eq_ignore_ascii_case(ans_trim)
                || c_trim.eq_ignore_ascii_case(ans_trim)
                || c_raw_trim.eq_ignore_ascii_case(ans_trim)
                || ans_lower.starts_with(&format!("{lbl_lower}."))
                || ans_lower.starts_with(&format!("{lbl_lower})"))
                || ans_lower == format!("option {lbl_lower}")
        });

        match matched {
            Some(choice) => {
                out.push(ValidatedAnswerItem {
                    question_id: q.id.clone(),
                    question_index: q.index,
                    suggested_choice_id: Some(choice.id.clone()),
                    suggested_answer_display: Some(format!(
                        "{}. {}",
                        choice.label,
                        choice.content.as_clean_text()
                    )),
                    explanation,
                    validation_status: ValidationStatus::Valid,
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

/// Incrementally extracts completed `RawAnswerItem` objects from a streamed JSON prefix
/// so partial answers appear immediately before the full LLM response completes.
pub fn extract_completed_items_from_stream_prefix(
    acc: &str,
    seen_ids: &mut HashSet<String>,
) -> Vec<RawAnswerItem> {
    let Some(items_pos) = acc.find("\"items\"") else {
        return Vec::new();
    };
    let Some(rel_arr) = acc[items_pos..].find('[') else {
        return Vec::new();
    };
    let arr_start = items_pos + rel_arr + 1;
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
                        && let Ok(item) = serde_json::from_str::<RawAnswerItem>(&acc[start..=idx])
                        && seen_ids.insert(item.question_id.clone())
                    {
                        out.push(item);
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

    let batches = build_batches(&params.exam.questions, params.max_batch_chars.max(2000));
    let total_batches = batches.len().max(1);
    let concurrency = params.max_parallel_batches.clamp(1, 4);
    let batch_sem = Arc::new(tokio::sync::Semaphore::new(concurrency));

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

            let req = build_prompt_request(&batch, mode, profile.send_raw_media);
            let (prog_tx, mut prog_rx) = mpsc::channel::<ProviderProgress>(32);

            let stream_task = partial_tx.clone().map(|ptx| {
                let batch_for_stream = batch.clone();
                tokio::spawn(async move {
                    let mut acc = String::new();
                    let mut seen_ids = HashSet::new();
                    while let Some(prog) = prog_rx.recv().await {
                        if let Some(delta) = prog.text_delta {
                            acc.push_str(&delta);
                            let raw_items =
                                extract_completed_items_from_stream_prefix(&acc, &mut seen_ids);
                            if !raw_items.is_empty() {
                                let normalized_raw: Vec<RawAnswerItem> = raw_items
                                    .into_iter()
                                    .filter_map(|mut r| {
                                        let qid = r.question_id.trim().trim_start_matches('#');
                                        if let Some(q) = batch_for_stream.iter().find(|q| {
                                            q.id == qid || (q.index + 1).to_string() == qid
                                        }) {
                                            r.question_id = q.id.clone();
                                            Some(r)
                                        } else {
                                            None
                                        }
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
                                    let (val_items, _) =
                                        validate_batch_answers(&matched_qs, &parsed_part, mode);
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

            let parsed = match parse_model_answer_set(&resp.text) {
                Ok(p) => Ok(p),
                Err(parse_err) if repair_malformed => {
                    logs.push(
                        LogLevel::Warn,
                        "AI",
                        Some(job_id_s),
                        "Output malformed, attempting single repair call",
                    );
                    let repair_req = ProviderRequest {
                        system_prompt: "Convert to STRICT valid JSON: {\"schema_version\":1,\"items\":[{\"question_id\":\"...\",\"suggested_answer\":\"...\",\"explanation\":\"...\",\"status\":\"answered\",\"warnings\":[]}]}".to_string(),
                        user_prompt: resp.text.clone(),
                        questions_json: "[]".to_string(),
                        expect_json: true,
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
                }
                Err(parse_err) => Err(parse_err),
            };

            let (validated, batch_needs_review) = match parsed {
                Ok(p) => validate_batch_answers(&batch, &p, mode),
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
                    attempt_count: 1,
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
    use genio_domain::{Choice, ContentBlock, SafeMetadata};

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

        // Invalid choice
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
    fn batch_builder_splits_by_character_budget() {
        let qs = sample_questions();
        let batches = build_batches(&qs, 10); // tiny budget forces 1 per batch
        assert_eq!(batches.len(), 2);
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
}
