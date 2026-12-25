use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const SENSITIVE_FIELD_MARKERS: &[&str] = &[
    "token",
    "accesstoken",
    "refreshtoken",
    "cookie",
    "authorization",
    "apikey",
    "api_key",
    "x-goog-api-key",
    "x-api-key",
    "password",
    "secret",
    "accountid",
    "accountname",
    "fullname",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: DateTime<Utc>,
    pub level: LogLevel,
    pub module: String,
    pub job_id: Option<String>,
    pub message: String,
}

#[derive(Clone)]
pub struct RedactedLogStore {
    inner: Arc<Mutex<VecDeque<LogEntry>>>,
    capacity: usize,
}

impl Default for RedactedLogStore {
    fn default() -> Self {
        Self::new(1000)
    }
}

impl RedactedLogStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(VecDeque::with_capacity(capacity))),
            capacity,
        }
    }

    pub fn push(
        &self,
        level: LogLevel,
        module: impl Into<String>,
        job_id: Option<String>,
        message: &str,
    ) {
        let redacted = redact_text(message);
        let entry = LogEntry {
            timestamp: Utc::now(),
            level,
            module: module.into(),
            job_id,
            message: redacted,
        };
        if let Ok(mut guard) = self.inner.lock() {
            if guard.len() >= self.capacity {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    pub fn snapshot(&self) -> Vec<LogEntry> {
        self.inner
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.clear();
        }
    }

    pub fn export_redacted_bundle(&self, extra_diagnostics: &str) -> String {
        let mut out = String::from("=== MINATO IOE REDACTED DIAGNOSTICS ===\n");
        out.push_str(&redact_text(extra_diagnostics));
        out.push_str("\n\n=== LOGS ===\n");
        for entry in self.snapshot() {
            let job = entry.job_id.as_deref().unwrap_or("-");
            out.push_str(&format!(
                "{} [{:?}] [{}] [job={}] {}\n",
                entry.timestamp.to_rfc3339(),
                entry.level,
                entry.module,
                job,
                entry.message
            ));
        }
        out
    }
}

/// Redacts common credential patterns (Bearer tokens, Google AIza keys, sk- keys, key=value pairs).
pub fn redact_text(input: &str) -> String {
    let mut out = input.to_string();

    // Redact known token prefixes without needing regex crate
    for prefix in ["AIza", "sk-", "gho_", "ghp_", "Bearer ", "bearer "] {
        let mut search_start = 0;
        while let Some(rel) = out[search_start..].find(prefix) {
            let start = search_start + rel;
            let token_start = if prefix.ends_with(' ') {
                start + prefix.len()
            } else {
                start
            };
            let end = out[token_start..]
                .find(|c: char| {
                    c.is_whitespace() || ['"', '\'', ',', ';', '&', ')', '}'].contains(&c)
                })
                .map(|i| token_start + i)
                .unwrap_or(out.len());
            if end > token_start + 4 {
                out.replace_range(token_start..end, "[REDACTED]");
                search_start = token_start + "[REDACTED]".len();
            } else {
                search_start = start + prefix.len();
            }
        }
    }

    // Redact query/header key=value forms
    for marker in SENSITIVE_FIELD_MARKERS {
        let lower = out.to_ascii_lowercase();
        if let Some(pos) = lower.find(marker) {
            let after = &out[pos + marker.len()..];
            if let Some(sep_offset) = after.find(['=', ':'])
                && sep_offset <= 3
            {
                let val_start = pos + marker.len() + sep_offset + 1;
                let trimmed = out[val_start..].trim_start_matches([' ', '"', '\'']);
                let skip = out[val_start..].len() - trimmed.len();
                let real_start = val_start + skip;
                let end = out[real_start..]
                    .find(['"', '\'', '&', '\n', '\r', ',', '}'])
                    .map(|i| real_start + i)
                    .unwrap_or(out.len());
                if end > real_start && &out[real_start..end] != "[REDACTED]" {
                    out.replace_range(real_start..end, "[REDACTED]");
                }
            }
        }
    }

    out
}

pub fn init_logging(log_dir: &Path, debug_enabled: bool) -> Option<WorkerGuard> {
    let _ = std::fs::create_dir_all(log_dir);
    let file_appender = tracing_appender::rolling::daily(log_dir, "minato-ioe.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let level = if debug_enabled { "debug" } else { "info" };
    let filter = EnvFilter::try_new(format!("genio={level},warn"))
        .unwrap_or_else(|_| EnvFilter::new("info"));

    let layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_target(true);

    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(layer)
        .try_init();

    Some(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_api_keys_and_bearer_tokens() {
        let s = "Authorization: Bearer super_secret_token_12345 and AIzaSyFakeKey987654321 and sk-proj-abc123456";
        let redacted = redact_text(s);
        assert!(!redacted.contains("super_secret_token_12345"));
        assert!(!redacted.contains("AIzaSyFakeKey987654321"));
        assert!(!redacted.contains("sk-proj-abc123456"));
        assert!(redacted.contains("[REDACTED]"));
    }

    #[test]
    fn log_store_redacts_pushed_entries() {
        let store = RedactedLogStore::new(10);
        store.push(
            LogLevel::Info,
            "Provider",
            Some("job-1".into()),
            "apiKey=my_secret_value_99",
        );
        let entries = store.snapshot();
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].message.contains("my_secret_value_99"));
    }
}
