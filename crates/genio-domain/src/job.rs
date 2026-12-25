use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::AnalysisMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Created,
    Queued,
    ValidatingInput,
    PreparingRequest,
    Sending,
    Streaming,
    WaitingRetry,
    ParsingOutput,
    ValidatingOutput,
    Persisting,
    Completed,
    NeedsReview,
    Failed,
    Cancelled,
    Interrupted,
}

impl JobState {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed
                | Self::NeedsReview
                | Self::Failed
                | Self::Cancelled
                | Self::Interrupted
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::ValidatingInput
                | Self::PreparingRequest
                | Self::Sending
                | Self::Streaming
                | Self::WaitingRetry
                | Self::ParsingOutput
                | Self::ValidatingOutput
                | Self::Persisting
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Queued => "queued",
            Self::ValidatingInput => "validating_input",
            Self::PreparingRequest => "preparing_request",
            Self::Sending => "sending",
            Self::Streaming => "streaming",
            Self::WaitingRetry => "waiting_retry",
            Self::ParsingOutput => "parsing_output",
            Self::ValidatingOutput => "validating_output",
            Self::Persisting => "persisting",
            Self::Completed => "completed",
            Self::NeedsReview => "needs_review",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisJob {
    pub id: Uuid,
    pub exam_id: Uuid,
    pub provider_profile_id: String,
    pub mode: AnalysisMode,
    pub state: JobState,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisBatchRecord {
    pub job_id: Uuid,
    pub batch_index: usize,
    pub state: JobState,
    pub attempt_count: u32,
    pub duration_ms: Option<u64>,
}
