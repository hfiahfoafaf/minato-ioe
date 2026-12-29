use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSource {
    JsonImport,
    JsonPaste,
    BrowserCdp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapturedPayload {
    pub capture_id: Uuid,
    pub source: CaptureSource,
    pub source_url: Option<String>,
    pub captured_at: DateTime<Utc>,
    pub raw_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Audio,
    Image,
    Video,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaReference {
    pub kind: MediaKind,
    pub url: String,
    pub safe_scheme: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentBlock {
    PlainText(String),
    HtmlSanitized(String),
    Media(MediaReference),
    Composite(Vec<ContentBlock>),
    Unknown {
        kind: Option<String>,
        summary: String,
    },
}

impl ContentBlock {
    pub fn as_plain_text(&self) -> String {
        match self {
            Self::PlainText(s) => s.clone(),
            Self::HtmlSanitized(s) => s.clone(),
            Self::Media(m) => format!("[media: {}]", m.url),
            Self::Composite(items) => items
                .iter()
                .map(Self::as_plain_text)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Unknown { kind, summary } => {
                format!("[{}: {}]", kind.as_deref().unwrap_or("unknown"), summary)
            }
        }
    }

    /// Formats content cleanly for AI prompts and UI/popup display:
    /// converts `<u>...</u>` underlines to `【...】` (crucial for pronunciation/error questions),
    /// turns `<br>` / `<p>` breaks into newlines, strips residual HTML tags, and decodes entities.
    pub fn as_clean_text(&self) -> String {
        match self {
            Self::PlainText(s) => decode_common_entities(s),
            Self::HtmlSanitized(s) => clean_html_to_readable_text(s),
            Self::Media(m) => match m.kind {
                MediaKind::Audio => "[🔊 Audio]".to_string(),
                MediaKind::Image => "[🖼 Image]".to_string(),
                MediaKind::Video => "[🎬 Video]".to_string(),
                MediaKind::Other => format!("[media: {}]", m.url),
            },
            Self::Composite(items) => items
                .iter()
                .map(Self::as_clean_text)
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Unknown { kind, summary } => {
                format!("[{}: {}]", kind.as_deref().unwrap_or("unknown"), summary)
            }
        }
    }
}

pub fn decode_common_entities(s: &str) -> String {
    let named = s
        .replace("&nbsp;", " ")
        .replace("&NBSP;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&rdquo;", "\"")
        .replace("&ldquo;", "\"")
        .replace("&hellip;", "...")
        .replace("&ndash;", "-")
        .replace("&mdash;", "—");
    decode_numeric_entities(&named)
}

fn decode_numeric_entities(input: &str) -> String {
    if !input.contains("&#") {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && i + 2 < bytes.len()
            && bytes[i + 1] == b'#'
            && let Some(rel_semi) = input[i + 2..].find(';')
            && (1..=8).contains(&rel_semi)
        {
            let body = &input[i + 2..i + 2 + rel_semi];
            let code_opt = if let Some(hex_digits) =
                body.strip_prefix('x').or_else(|| body.strip_prefix('X'))
            {
                u32::from_str_radix(hex_digits, 16).ok()
            } else {
                body.parse::<u32>().ok()
            };
            if let Some(code) = code_opt
                && let Some(ch) = char::from_u32(code)
            {
                if code == 160 {
                    out.push(' ');
                } else {
                    out.push(ch);
                }
                i += 2 + rel_semi + 1;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn clean_html_to_readable_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = raw[i..].find('>')
        {
            let tag_inner = raw[i + 1..i + rel_end].trim();
            let lower = tag_inner.to_ascii_lowercase();
            let tag_name = lower
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            let is_closing = lower.starts_with('/');

            if !is_closing && tag_name == "u" {
                out.push('【');
            } else if is_closing && tag_name == "u" {
                out.push('】');
            } else if tag_name == "br"
                || (is_closing
                    && matches!(
                        tag_name,
                        "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4"
                    ))
            {
                out.push('\n');
            } else if !is_closing && tag_name == "li" {
                out.push_str("\n- ");
            }
            i += rel_end + 1;
            continue;
        }
        let ch = raw[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }

    let decoded = decode_common_entities(&out);
    decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionMode {
    MultipleChoice,
    TrueFalse,
    FillInBlank,
    SentenceSort,
    MatchingPairs,
    RemoveExtraLetter,
    FixError,
    OpenShortAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub content: ContentBlock,
}

impl Choice {
    pub fn safe_media_ref(&self) -> Option<&MediaReference> {
        match &self.content {
            ContentBlock::Media(m) if m.safe_scheme => Some(m),
            ContentBlock::Composite(items) => items.iter().find_map(|b| match b {
                ContentBlock::Media(m) if m.safe_scheme => Some(m),
                _ => None,
            }),
            _ => None,
        }
    }

    pub fn display_text(&self) -> String {
        match &self.content {
            ContentBlock::Media(m) if m.safe_scheme => match m.kind {
                MediaKind::Image => format!("[🖼 Hình {}]", self.label),
                MediaKind::Audio => format!("[🔊 Audio {}]", self.label),
                MediaKind::Video => format!("[🎬 Video {}]", self.label),
                MediaKind::Other => self.content.as_clean_text(),
            },
            _ => self.content.as_clean_text(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SafeMetadata {
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub index: usize,
    pub kind: Option<String>,
    pub format: Option<i64>,
    pub description: Option<ContentBlock>,
    pub prompt: ContentBlock,
    pub media: Vec<MediaReference>,
    pub choices: Vec<Choice>,
    pub points: Option<f64>,
    pub source_metadata: SafeMetadata,
}

impl Question {
    pub fn first_safe_audio_url(&self) -> Option<String> {
        self.media
            .iter()
            .find(|m| m.safe_scheme && m.kind == MediaKind::Audio)
            .map(|m| m.url.clone())
    }

    pub fn first_safe_image_url(&self) -> Option<String> {
        self.media
            .iter()
            .find(|m| m.safe_scheme && m.kind == MediaKind::Image)
            .map(|m| m.url.clone())
    }

    pub fn has_multimodal_media(&self) -> bool {
        self.media
            .iter()
            .any(|m| m.safe_scheme && matches!(m.kind, MediaKind::Audio | MediaKind::Image))
            || self.choices.iter().any(|c| {
                c.safe_media_ref()
                    .is_some_and(|m| matches!(m.kind, MediaKind::Audio | MediaKind::Image))
            })
    }

    /// Returns the character lengths of each contiguous blank run (`*+` or `_{2,}`) in the prompt.
    pub fn blank_run_lengths(&self) -> Vec<usize> {
        let text = self.prompt.as_clean_text();
        let chars: Vec<char> = text.chars().collect();
        let mut runs = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '*' {
                let start = i;
                while i < chars.len() && chars[i] == '*' {
                    i += 1;
                }
                runs.push(i - start);
            } else if chars[i] == '_' {
                let start = i;
                while i < chars.len() && chars[i] == '_' {
                    i += 1;
                }
                if i - start >= 2 {
                    runs.push(i - start);
                }
            } else {
                i += 1;
            }
        }
        runs
    }

    /// Classifies the semantic IOE question mode so prompting, validation, and UI badges
    /// accurately handle every IOE game type (including `thi-thu` `type=5` word-tile sorting).
    pub fn detect_mode(&self, game_type: Option<i64>) -> QuestionMode {
        let kind_str = self.kind.as_deref().map(str::trim);

        if kind_str == Some("7") || matches!(game_type, Some(2 | 6)) {
            return QuestionMode::MatchingPairs;
        }

        if kind_str == Some("3") || game_type == Some(5) {
            return QuestionMode::SentenceSort;
        }

        if kind_str == Some("5") && !self.choices.is_empty() {
            if self.looks_like_word_tile_sort(game_type) {
                return QuestionMode::SentenceSort;
            }
            return QuestionMode::MultipleChoice;
        }

        if game_type == Some(8) && self.choices.is_empty() {
            return QuestionMode::RemoveExtraLetter;
        }

        if kind_str == Some("1") {
            return QuestionMode::TrueFalse;
        }

        if kind_str == Some("2")
            || (matches!(game_type, Some(3 | 4 | 7 | 12)) && self.choices.is_empty())
        {
            return QuestionMode::FillInBlank;
        }

        if matches!(kind_str, Some("4" | "5" | "6")) && self.choices.is_empty() {
            return QuestionMode::FixError;
        }

        if kind_str == Some("10") || !self.choices.is_empty() {
            return QuestionMode::MultipleChoice;
        }

        if !self.blank_run_lengths().is_empty() {
            return QuestionMode::FillInBlank;
        }

        QuestionMode::OpenShortAnswer
    }

    fn looks_like_word_tile_sort(&self, game_type: Option<i64>) -> bool {
        if game_type == Some(15) {
            // In IOE `thi-thu` (gameId=15), `type === 5` always dispatches `onSortQuestion()`
            // where `ans[]` are the shuffled word/phrase tiles.
            return true;
        }
        let prompt_clean = self.prompt.as_clean_text();
        let prompt_trim = prompt_clean.trim();
        if prompt_trim.is_empty() {
            return true;
        }
        let combined_lower = format!(
            "{} {}",
            prompt_trim,
            self.description
                .as_ref()
                .map(ContentBlock::as_clean_text)
                .unwrap_or_default()
        )
        .to_ascii_lowercase();
        if [
            "sắp xếp",
            "sap xep",
            "reorder",
            "arrange",
            "put the words",
            "make a sentence",
            "build a sentence",
            "word order",
        ]
        .iter()
        .any(|kw| combined_lower.contains(kw))
        {
            return true;
        }
        if self.choices.len() != 4 {
            return true;
        }
        let has_punct_tile = self
            .choices
            .iter()
            .any(|c| matches!(c.content.as_clean_text().trim(), "." | "?" | "!" | ","));
        let starts_lower_count = self
            .choices
            .iter()
            .filter(|c| {
                c.content
                    .as_clean_text()
                    .trim()
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_lowercase())
            })
            .count();
        has_punct_tile || (starts_lower_count >= 2 && starts_lower_count < self.choices.len())
    }

    pub fn ioe_type_label(&self) -> &'static str {
        self.ioe_type_label_for(None)
    }

    pub fn ioe_type_label_for(&self, game_type: Option<i64>) -> &'static str {
        let has_audio = self.first_safe_audio_url().is_some();
        match self.detect_mode(game_type) {
            QuestionMode::TrueFalse => {
                if has_audio {
                    "Nghe Đúng / Sai"
                } else {
                    "Đúng / Sai"
                }
            }
            QuestionMode::FillInBlank => {
                if has_audio {
                    "Nghe điền từ"
                } else {
                    "Điền từ"
                }
            }
            QuestionMode::SentenceSort => "Sắp xếp câu",
            QuestionMode::MatchingPairs => "Bài nối cặp",
            QuestionMode::RemoveExtraLetter => "Bỏ chữ thừa",
            QuestionMode::FixError => "Tìm / Sửa lỗi",
            QuestionMode::MultipleChoice => {
                if has_audio {
                    "Nghe chọn đáp án"
                } else {
                    "Trắc nghiệm"
                }
            }
            QuestionMode::OpenShortAnswer => match self.kind.as_deref().map(str::trim) {
                Some("8" | "9") => {
                    if has_audio {
                        "Nghe gõ từ"
                    } else {
                        "Gõ từ"
                    }
                }
                _ if has_audio => "Nghe hiểu",
                _ => "Tự luận ngắn",
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseWarning {
    pub question_index: Option<usize>,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExamSnapshot {
    pub id: Uuid,
    pub source: CaptureSource,
    pub captured_at: DateTime<Utc>,
    pub source_exam_id: Option<String>,
    pub title: Option<String>,
    #[serde(default)]
    pub shared_context: Option<ContentBlock>,
    #[serde(default)]
    pub shared_media: Vec<MediaReference>,
    #[serde(default)]
    pub game_type: Option<i64>,
    #[serde(default)]
    pub instruction: Option<String>,
    pub questions: Vec<Question>,
    pub warnings: Vec<ParseWarning>,
    pub payload_hash: String,
    pub schema_fingerprint: String,
}

impl ExamSnapshot {
    /// Returns the shared reading passage / shared text context if present and non-empty.
    pub fn shared_context_text(&self) -> Option<String> {
        let block = self.shared_context.as_ref()?;
        let txt = match block {
            ContentBlock::Media(_) => return None,
            other => other.as_clean_text(),
        };
        let trimmed = txt.trim();
        if trimmed.is_empty() || matches!(trimmed, "[🔊 Audio]" | "[🖼 Image]" | "[🎬 Video]")
        {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseReport {
    pub snapshot: ExamSnapshot,
    pub total_raw_items: usize,
    pub parsed_count: usize,
    pub skipped_count: usize,
    pub redacted_fields_count: usize,
}
