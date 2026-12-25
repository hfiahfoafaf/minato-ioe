use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::AnalysisMode;
use crate::error::ErrorAction;
use crate::exam::CaptureSource;
use crate::job::JobState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppLifecycleState {
    Booting,
    Ready,
    Degraded,
    SecretsUnavailable,
    ShuttingDown,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureState {
    Idle,
    DiscoveringBrowser,
    LaunchingBrowser,
    WaitingForUser,
    Listening,
    PayloadReceived,
    Stopping,
    Stopped,
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureSummary {
    pub capture_id: Uuid,
    pub source: CaptureSource,
    pub payload_hash: String,
    pub captured_at: DateTime<Utc>,
    pub duplicate_detected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExamSummary {
    pub exam_id: Uuid,
    pub title: Option<String>,
    pub question_count: usize,
    pub warning_count: usize,
    pub payload_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSummary {
    pub job_id: Uuid,
    pub exam_id: Uuid,
    pub exam_title: Option<String>,
    pub provider_profile_id: String,
    pub provider_name: String,
    pub mode: AnalysisMode,
    pub state: JobState,
    pub created_at: DateTime<Utc>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobProgress {
    pub job_id: Uuid,
    pub state: JobState,
    pub completed_batches: usize,
    pub total_batches: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryInfo {
    pub job_id: Uuid,
    pub attempt: u32,
    pub max_attempts: u32,
    pub wait_seconds: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultSummary {
    pub job_id: Uuid,
    pub exam_id: Uuid,
    pub total_questions: usize,
    pub valid_count: usize,
    pub needs_review_count: usize,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobFailureSummary {
    pub job_id: Uuid,
    pub error_code: String,
    pub safe_message: String,
    pub action: ErrorAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderTestSummary {
    pub profile_id: String,
    pub ok: bool,
    pub status_code: Option<u16>,
    pub duration_ms: u64,
    pub category: String,
    pub safe_message: String,
    pub redacted_preview: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub id: Uuid,
    pub level: NotificationLevel,
    pub title: String,
    pub message: String,
    pub action: ErrorAction,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AppEvent {
    AppReady,
    LifecycleChanged(AppLifecycleState),
    ConfigChanged,
    CaptureStateChanged(CaptureState),
    CaptureFeedEntry(String),
    PayloadCaptured(CaptureSummary),
    QuestionsNormalized(ExamSummary),
    JobQueued(JobSummary),
    JobProgress(JobProgress),
    JobRetrying(RetryInfo),
    JobCompleted(ResultSummary),
    JobNeedsReview(ResultSummary),
    JobFailed(JobFailureSummary),
    ProviderTestFinished(ProviderTestSummary),
    StorageWarning(String),
    Notification(Notification),
}
