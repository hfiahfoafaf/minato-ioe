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
    s.replace("&nbsp;", " ")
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
        .replace("&mdash;", "—")
}

pub fn clean_html_to_readable_text(raw: &str) -> String {
    let mut s = raw
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n")
        .replace("<BR>", "\n")
        .replace("</p>", "\n")
        .replace("</div>", "\n")
        .replace("<u>", "【")
        .replace("</u>", "】")
        .replace("<U>", "【")
        .replace("</U>", "】");

    // Strip remaining HTML tags safely while keeping their inner text
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    s = decode_common_entities(&out);
    s.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub content: ContentBlock,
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

    pub fn ioe_type_label(&self) -> &'static str {
        let has_audio = self.first_safe_audio_url().is_some();
        match self.kind.as_deref().map(str::trim) {
            Some("1") => "Đúng / Sai",
            Some("2") => {
                if has_audio {
                    "Nghe điền từ"
                } else {
                    "Điền từ"
                }
            }
            Some("3") => "Sắp xếp câu",
            Some("4" | "5" | "6") => "Tìm / Sửa lỗi",
            Some("7") => "Bài nối cặp",
            Some("8" | "9") => {
                if has_audio {
                    "Nghe gõ từ"
                } else {
                    "Gõ từ"
                }
            }
            Some("10") => {
                if has_audio {
                    "Nghe chọn đáp án"
                } else {
                    "Trắc nghiệm"
                }
            }
            _ if has_audio && self.choices.is_empty() => "Nghe hiểu",
            _ if !self.choices.is_empty() => "Trắc nghiệm",
            _ => "Tự luận ngắn",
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
    pub questions: Vec<Question>,
    pub warnings: Vec<ParseWarning>,
    pub payload_hash: String,
    pub schema_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseReport {
    pub snapshot: ExamSnapshot,
    pub total_raw_items: usize,
    pub parsed_count: usize,
    pub skipped_count: usize,
    pub redacted_fields_count: usize,
}
