use chrono::{DateTime, Utc};
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use std::fmt;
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

fn default_schema_version() -> u32 {
    1
}

fn deserialize_string_or_number<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    struct StringOrNumberVisitor;

    impl<'de> Visitor<'de> for StringOrNumberVisitor {
        type Value = String;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a string or number")
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(v.to_string())
        }

        fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
            Ok(v)
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(v.to_string())
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(v.to_string())
        }

        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            if v.fract() == 0.0 {
                Ok((v as i64).to_string())
            } else {
                Ok(v.to_string())
            }
        }
    }

    deserializer.deserialize_any(StringOrNumberVisitor)
}

fn deserialize_opt_string_lenient<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptLenientVisitor;

    impl<'de> Visitor<'de> for OptLenientVisitor {
        type Value = Option<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("null, string, number, bool, or string sequence")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
            Ok(Some(v))
        }

        fn visit_bool<E: de::Error>(self, v: bool) -> Result<Self::Value, E> {
            Ok(Some(if v { "True" } else { "False" }.to_string()))
        }

        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(Some(v.to_string()))
        }

        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            if v.fract() == 0.0 {
                Ok(Some((v as i64).to_string()))
            } else {
                Ok(Some(v.to_string()))
            }
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut parts = Vec::new();
            while let Some(elem) = seq.next_element::<String>()? {
                if !elem.trim().is_empty() {
                    parts.push(elem);
                }
            }
            if parts.is_empty() {
                Ok(None)
            } else {
                Ok(Some(parts.join(", ")))
            }
        }
    }

    deserializer.deserialize_any(OptLenientVisitor)
}

fn deserialize_null_or_pairs<'de, D>(deserializer: D) -> Result<Vec<MatchingPair>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Vec<MatchingPair>>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_null_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct StringOrVecVisitor;

    impl<'de> Visitor<'de> for StringOrVecVisitor {
        type Value = Vec<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("null, string, or array of strings")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![trimmed.to_string()])
            }
        }

        fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                Ok(Vec::new())
            } else {
                Ok(vec![trimmed.to_string()])
            }
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while let Some(elem) = seq.next_element::<Option<String>>()? {
                if let Some(s) = elem
                    && !s.trim().is_empty()
                {
                    out.push(s.trim().to_string());
                }
            }
            Ok(out)
        }
    }

    deserializer.deserialize_any(StringOrVecVisitor)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawAnswerItem {
    #[serde(
        alias = "id",
        alias = "qid",
        alias = "questionId",
        deserialize_with = "deserialize_string_or_number"
    )]
    pub question_id: String,
    #[serde(
        default,
        alias = "answer",
        alias = "ans",
        alias = "correct_answer",
        alias = "selected_answer",
        deserialize_with = "deserialize_opt_string_lenient"
    )]
    pub suggested_answer: Option<String>,
    #[serde(
        default,
        alias = "reason",
        alias = "note",
        alias = "rationale",
        deserialize_with = "deserialize_opt_string_lenient"
    )]
    pub explanation: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_string_lenient")]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_or_pairs")]
    pub pairs: Vec<MatchingPair>,
    #[serde(default, deserialize_with = "deserialize_null_string_or_vec")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedAnswerSet {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(alias = "answers", alias = "results", alias = "questions")]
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
