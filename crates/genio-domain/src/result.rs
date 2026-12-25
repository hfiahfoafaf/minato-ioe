use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::AnalysisMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationStatus {
    Valid,
    Ambiguous,
    Invalid,
    Missing,
    Duplicate,
}

impl ValidationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Ambiguous => "ambiguous",
            Self::Invalid => "invalid",
            Self::Missing => "missing",
            Self::Duplicate => "duplicate",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatchingPair {
    pub left: String,
    pub right: String,
}

/// Extracts matching pairs (`A -> B`, `A → B`, `A ↔ B`, `A => B`) from answer text.
pub fn parse_matching_pairs(text: &str) -> Vec<MatchingPair> {
    let mut pairs = Vec::new();
    for raw_line in text.split(['\n', ';', '|']) {
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Strip optional bullet / numbering prefix like "1. ", "1) ", "- ", "• "
        if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("• ")) {
            line = rest.trim();
        } else if let Some(dot_pos) = line.find(['.', ')'])
            && dot_pos > 0
            && dot_pos <= 3
            && line[..dot_pos].chars().all(|c| c.is_ascii_digit())
        {
            line = line[dot_pos + 1..].trim();
        }

        let sep = [
            " -> ",
            " → ",
            " ↔ ",
            " => ",
            " —> ",
            " ──> ",
            "->",
            "→",
            "↔",
            "=>",
        ]
        .iter()
        .find_map(|s| line.split_once(s));
        if let Some((l, r)) = sep {
            let left = l.trim();
            let right = r.trim();
            if !left.is_empty() && !right.is_empty() {
                pairs.push(MatchingPair {
                    left: left.to_string(),
                    right: right.to_string(),
                });
            }
        }
    }
    pairs
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawAnswerItem {
    pub question_id: String,
    pub suggested_answer: Option<String>,
    pub explanation: Option<String>,
    pub status: Option<String>,
    #[serde(default)]
    pub pairs: Vec<MatchingPair>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedAnswerSet {
    pub schema_version: u32,
    pub items: Vec<RawAnswerItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidatedAnswerItem {
    pub question_id: String,
    pub question_index: usize,
    pub suggested_choice_id: Option<String>,
    pub suggested_answer_display: Option<String>,
    pub explanation: String,
    pub validation_status: ValidationStatus,
    #[serde(default)]
    pub pairs: Vec<MatchingPair>,
    pub warnings: Vec<String>,
    pub reviewed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisResultRecord {
    pub job_id: Uuid,
    pub exam_id: Uuid,
    pub exam_title: Option<String>,
    pub provider_profile_id: String,
    pub provider_name: String,
    pub model: String,
    pub mode: AnalysisMode,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub items: Vec<ValidatedAnswerItem>,
    pub needs_review: bool,
}
