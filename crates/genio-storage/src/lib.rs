use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};
use genio_domain::{
    AnalysisBatchRecord, AnalysisJob, AnalysisMode, AnalysisResultRecord, CaptureSource,
    ExamSnapshot, GenioError, JobState, JobSummary, Question, ValidatedAnswerItem,
    ValidationStatus, parse_matching_pairs,
};
use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const CURRENT_SCHEMA_VERSION: i64 = 2;

#[derive(Debug, Clone)]
pub struct HistoryQuery {
    pub search: String,
    pub state_filter: Option<JobState>,
    pub provider_filter: Option<String>,
    pub newest_first: bool,
    pub limit: usize,
    pub offset: usize,
}

impl Default for HistoryQuery {
    fn default() -> Self {
        Self {
            search: String::new(),
            state_filter: None,
            provider_filter: None,
            newest_first: true,
            limit: 200,
            offset: 0,
        }
    }
}

enum StorageCommand {
    SaveExamSnapshot {
        snapshot: ExamSnapshot,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    FindRecentExamByHash {
        payload_hash: String,
        since: DateTime<Utc>,
        reply: oneshot::Sender<Result<Option<Uuid>, GenioError>>,
    },
    LoadExamSnapshot {
        exam_id: Uuid,
        reply: oneshot::Sender<Result<Option<ExamSnapshot>, GenioError>>,
    },
    SaveJob {
        job: AnalysisJob,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    UpdateJobState {
        job_id: Uuid,
        state: JobState,
        started_at: Option<DateTime<Utc>>,
        finished_at: Option<DateTime<Utc>>,
        error_code: Option<String>,
        error_message: Option<String>,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    SaveBatch {
        batch: AnalysisBatchRecord,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    SaveResult {
        result: AnalysisResultRecord,
        history_limit: usize,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    LoadResult {
        job_id: Uuid,
        reply: oneshot::Sender<Result<Option<AnalysisResultRecord>, GenioError>>,
    },
    FindLatestResultByHash {
        payload_hash: String,
        reply: oneshot::Sender<Result<Option<AnalysisResultRecord>, GenioError>>,
    },
    QueryHistory {
        query: HistoryQuery,
        reply: oneshot::Sender<Result<Vec<JobSummary>, GenioError>>,
    },
    MarkItemReviewed {
        job_id: Uuid,
        question_id: String,
        reviewed: bool,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    DeleteJob {
        job_id: Uuid,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    DeleteJobsBatch {
        job_ids: Vec<Uuid>,
        reply: oneshot::Sender<Result<usize, GenioError>>,
    },
    ClearHistory {
        reply: oneshot::Sender<Result<usize, GenioError>>,
    },
    RecoverInterruptedJobs {
        reply: oneshot::Sender<Result<usize, GenioError>>,
    },
    IntegrityCheck {
        reply: oneshot::Sender<Result<String, GenioError>>,
    },
    BackupTo {
        dest_path: PathBuf,
        reply: oneshot::Sender<Result<(), GenioError>>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
pub struct StorageHandle {
    tx: mpsc::Sender<StorageCommand>,
}

impl StorageHandle {
    pub fn open(db_path: PathBuf) -> Result<Self, GenioError> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| GenioError::Storage {
                code: "DB_DIR_CREATE_FAILED".to_string(),
                user_message: "Không thể tạo thư mục dữ liệu cho database.".to_string(),
                technical_detail: e.to_string(),
            })?;
        }

        let (tx, mut rx) = mpsc::channel::<StorageCommand>(128);
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<(), GenioError>>(1);

        std::thread::Builder::new()
            .name("genio-storage-actor".to_string())
            .spawn(move || {
                let mut conn = match open_and_migrate(&db_path) {
                    Ok(c) => {
                        let _ = init_tx.send(Ok(()));
                        c
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };

                while let Some(cmd) = rx.blocking_recv() {
                    match cmd {
                        StorageCommand::SaveExamSnapshot { snapshot, reply } => {
                            let _ = reply.send(db_save_exam_snapshot(&mut conn, &snapshot));
                        }
                        StorageCommand::FindRecentExamByHash {
                            payload_hash,
                            since,
                            reply,
                        } => {
                            let _ = reply.send(db_find_recent_exam(&conn, &payload_hash, since));
                        }
                        StorageCommand::LoadExamSnapshot { exam_id, reply } => {
                            let _ = reply.send(db_load_exam_snapshot(&conn, exam_id));
                        }
                        StorageCommand::SaveJob { job, reply } => {
                            let _ = reply.send(db_save_job(&conn, &job));
                        }
                        StorageCommand::UpdateJobState {
                            job_id,
                            state,
                            started_at,
                            finished_at,
                            error_code,
                            error_message,
                            reply,
                        } => {
                            let _ = reply.send(db_update_job_state(
                                &conn,
                                job_id,
                                state,
                                started_at,
                                finished_at,
                                error_code.as_deref(),
                                error_message.as_deref(),
                            ));
                        }
                        StorageCommand::SaveBatch { batch, reply } => {
                            let _ = reply.send(db_save_batch(&conn, &batch));
                        }
                        StorageCommand::SaveResult {
                            result,
                            history_limit,
                            reply,
                        } => {
                            let _ = reply.send(db_save_result(&mut conn, &result, history_limit));
                        }
                        StorageCommand::LoadResult { job_id, reply } => {
                            let _ = reply.send(db_load_result(&conn, job_id));
                        }
                        StorageCommand::FindLatestResultByHash {
                            payload_hash,
                            reply,
                        } => {
                            let _ = reply.send(db_find_latest_result_by_hash(&conn, &payload_hash));
                        }
                        StorageCommand::QueryHistory { query, reply } => {
                            let _ = reply.send(db_query_history(&conn, &query));
                        }
                        StorageCommand::MarkItemReviewed {
                            job_id,
                            question_id,
                            reviewed,
                            reply,
                        } => {
                            let _ =
                                reply.send(db_mark_reviewed(&conn, job_id, &question_id, reviewed));
                        }
                        StorageCommand::DeleteJob { job_id, reply } => {
                            let _ = reply.send(db_delete_job(&mut conn, job_id));
                        }
                        StorageCommand::DeleteJobsBatch { job_ids, reply } => {
                            let _ = reply.send(db_delete_jobs_batch(&mut conn, &job_ids));
                        }
                        StorageCommand::ClearHistory { reply } => {
                            let _ = reply.send(db_clear_history(&mut conn));
                        }
                        StorageCommand::RecoverInterruptedJobs { reply } => {
                            let _ = reply.send(db_recover_interrupted(&conn));
                        }
                        StorageCommand::IntegrityCheck { reply } => {
                            let res = conn
                                .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                                .map_err(|e| {
                                    map_sql_err("DB_INTEGRITY_CMD", "Lỗi kiểm tra DB.", e)
                                });
                            let _ = reply.send(res);
                        }
                        StorageCommand::BackupTo { dest_path, reply } => {
                            let _ = reply.send(backup_database_online(&conn, &dest_path));
                        }
                        StorageCommand::Shutdown { reply } => {
                            let _ = reply.send(());
                            break;
                        }
                    }
                }
            })
            .map_err(|e| GenioError::Storage {
                code: "STORAGE_THREAD_SPAWN_FAILED".to_string(),
                user_message: "Không thể khởi chạy Storage Actor.".to_string(),
                technical_detail: e.to_string(),
            })?;

        init_rx.recv().map_err(|e| GenioError::Storage {
            code: "STORAGE_INIT_CHANNEL_CLOSED".to_string(),
            user_message: "Storage Actor dừng bất ngờ khi khởi động.".to_string(),
            technical_detail: e.to_string(),
        })??;

        Ok(Self { tx })
    }

    async fn call<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<Result<T, GenioError>>) -> StorageCommand,
    ) -> Result<T, GenioError> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(build(tx))
            .await
            .map_err(|_| GenioError::Storage {
                code: "STORAGE_CHANNEL_CLOSED".to_string(),
                user_message: "Kênh lưu trữ đã đóng.".to_string(),
                technical_detail: "storage actor mpsc closed".to_string(),
            })?;
        rx.await.map_err(|_| GenioError::Storage {
            code: "STORAGE_REPLY_DROPPED".to_string(),
            user_message: "Storage Actor không phản hồi.".to_string(),
            technical_detail: "oneshot dropped".to_string(),
        })?
    }

    pub async fn save_exam_snapshot(&self, snapshot: ExamSnapshot) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::SaveExamSnapshot { snapshot, reply })
            .await
    }

    pub async fn find_recent_exam_by_hash(
        &self,
        payload_hash: String,
        since: DateTime<Utc>,
    ) -> Result<Option<Uuid>, GenioError> {
        self.call(|reply| StorageCommand::FindRecentExamByHash {
            payload_hash,
            since,
            reply,
        })
        .await
    }

    pub async fn load_exam_snapshot(
        &self,
        exam_id: Uuid,
    ) -> Result<Option<ExamSnapshot>, GenioError> {
        self.call(|reply| StorageCommand::LoadExamSnapshot { exam_id, reply })
            .await
    }

    pub async fn save_job(&self, job: AnalysisJob) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::SaveJob { job, reply })
            .await
    }

    pub async fn update_job_state(
        &self,
        job_id: Uuid,
        state: JobState,
        started_at: Option<DateTime<Utc>>,
        finished_at: Option<DateTime<Utc>>,
        error_code: Option<String>,
        error_message: Option<String>,
    ) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::UpdateJobState {
            job_id,
            state,
            started_at,
            finished_at,
            error_code,
            error_message,
            reply,
        })
        .await
    }

    pub async fn save_batch(&self, batch: AnalysisBatchRecord) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::SaveBatch { batch, reply })
            .await
    }

    pub async fn save_result(
        &self,
        result: AnalysisResultRecord,
        history_limit: usize,
    ) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::SaveResult {
            result,
            history_limit,
            reply,
        })
        .await
    }

    pub async fn load_result(
        &self,
        job_id: Uuid,
    ) -> Result<Option<AnalysisResultRecord>, GenioError> {
        self.call(|reply| StorageCommand::LoadResult { job_id, reply })
            .await
    }

    pub async fn find_latest_result_by_payload_hash(
        &self,
        payload_hash: String,
    ) -> Result<Option<AnalysisResultRecord>, GenioError> {
        self.call(|reply| StorageCommand::FindLatestResultByHash {
            payload_hash,
            reply,
        })
        .await
    }

    pub async fn query_history(&self, query: HistoryQuery) -> Result<Vec<JobSummary>, GenioError> {
        self.call(|reply| StorageCommand::QueryHistory { query, reply })
            .await
    }

    pub async fn mark_item_reviewed(
        &self,
        job_id: Uuid,
        question_id: String,
        reviewed: bool,
    ) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::MarkItemReviewed {
            job_id,
            question_id,
            reviewed,
            reply,
        })
        .await
    }

    pub async fn delete_job(&self, job_id: Uuid) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::DeleteJob { job_id, reply })
            .await
    }

    pub async fn delete_jobs_batch(&self, job_ids: Vec<Uuid>) -> Result<usize, GenioError> {
        self.call(|reply| StorageCommand::DeleteJobsBatch { job_ids, reply })
            .await
    }

    pub async fn clear_history(&self) -> Result<usize, GenioError> {
        self.call(|reply| StorageCommand::ClearHistory { reply })
            .await
    }

    pub async fn recover_interrupted_jobs(&self) -> Result<usize, GenioError> {
        self.call(|reply| StorageCommand::RecoverInterruptedJobs { reply })
            .await
    }

    pub async fn integrity_check(&self) -> Result<String, GenioError> {
        self.call(|reply| StorageCommand::IntegrityCheck { reply })
            .await
    }

    pub async fn backup_to(&self, dest_path: PathBuf) -> Result<(), GenioError> {
        self.call(|reply| StorageCommand::BackupTo { dest_path, reply })
            .await
    }

    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        if self
            .tx
            .send(StorageCommand::Shutdown { reply: tx })
            .await
            .is_ok()
        {
            let _ = rx.await;
        }
    }
}

fn map_sql_err(code: &str, msg: &str, err: rusqlite::Error) -> GenioError {
    GenioError::Storage {
        code: code.to_string(),
        user_message: msg.to_string(),
        technical_detail: err.to_string(),
    }
}

fn open_and_migrate(db_path: &Path) -> Result<Connection, GenioError> {
    let conn = match Connection::open(db_path) {
        Ok(c) => c,
        Err(e) => {
            backup_corrupt_file(db_path);
            return Err(map_sql_err(
                "DB_OPEN_FAILED",
                "Không thể mở database SQLite. File lỗi (nếu có) đã được sao lưu.",
                e,
            ));
        }
    };

    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| map_sql_err("DB_BUSY_TIMEOUT", "Lỗi cấu hình SQLite busy_timeout.", e))?;

    if let Err(e) = conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;") {
        drop(conn);
        backup_corrupt_file(db_path);
        return Err(map_sql_err(
            "DB_PRAGMA_FAILED",
            "Database có dấu hiệu hỏng; đã sao lưu bản hỏng để khôi phục.",
            e,
        ));
    }

    let check: Result<String, _> = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0));
    match check {
        Ok(val) if val.eq_ignore_ascii_case("ok") => {}
        Ok(other) => {
            drop(conn);
            backup_corrupt_file(db_path);
            return Err(GenioError::Storage {
                code: "DB_INTEGRITY_FAILED".to_string(),
                user_message: "Kiểm tra toàn vẹn database thất bại; file hỏng đã được sao lưu."
                    .to_string(),
                technical_detail: format!("quick_check={other}"),
            });
        }
        Err(e) => {
            drop(conn);
            backup_corrupt_file(db_path);
            return Err(map_sql_err(
                "DB_INTEGRITY_ERROR",
                "Không thể kiểm tra toàn vẹn database; file hỏng đã được sao lưu.",
                e,
            ));
        }
    }

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );",
    )
    .map_err(|e| map_sql_err("DB_MIGRATION_TABLE", "Lỗi tạo bảng schema_migrations.", e))?;

    let current_ver: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if current_ver < CURRENT_SCHEMA_VERSION {
        if db_path.exists() && current_ver > 0 {
            let backup_path = db_path.with_extension(format!("db.bak-v{current_ver}"));
            let _ = backup_database_online(&conn, &backup_path);
        }
        if current_ver < 1 {
            apply_v1(&conn)?;
        }
        if current_ver < 2 {
            apply_v2(&conn)?;
        }
    }

    set_private_db_permissions(db_path);

    Ok(conn)
}

fn set_private_db_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path.exists() {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn backup_database_online(src_conn: &Connection, dest_path: &Path) -> Result<(), GenioError> {
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| GenioError::Storage {
            code: "DB_BACKUP_DIR_FAILED".to_string(),
            user_message: "Không thể tạo thư mục backup database.".to_string(),
            technical_detail: e.to_string(),
        })?;
    }
    let mut dst_conn = Connection::open(dest_path)
        .map_err(|e| map_sql_err("DB_BACKUP_OPEN", "Không thể mở file backup database.", e))?;
    let backup = rusqlite::backup::Backup::new(src_conn, &mut dst_conn)
        .map_err(|e| map_sql_err("DB_BACKUP_INIT", "Lỗi khởi tạo SQLite backup.", e))?;
    backup
        .run_to_completion(32, Duration::from_millis(20), None)
        .map_err(|e| map_sql_err("DB_BACKUP_RUN", "Lỗi sao lưu SQLite database.", e))?;
    set_private_db_permissions(dest_path);
    Ok(())
}

fn backup_corrupt_file(db_path: &Path) {
    if db_path.exists() {
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let corrupt = db_path.with_extension(format!("corrupt-{ts}"));
        let _ = std::fs::rename(db_path, corrupt);
    }
}

fn apply_v1(conn: &Connection) -> Result<(), GenioError> {
    conn.execute_batch(
        "
        BEGIN;
        CREATE TABLE IF NOT EXISTS exam_snapshots (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            captured_at TEXT NOT NULL,
            source_exam_id TEXT,
            title TEXT,
            question_count INTEGER NOT NULL,
            warnings_json TEXT NOT NULL,
            payload_hash TEXT NOT NULL,
            schema_fingerprint TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_exam_hash ON exam_snapshots(payload_hash, captured_at);

        CREATE TABLE IF NOT EXISTS questions (
            exam_id TEXT NOT NULL,
            q_index INTEGER NOT NULL,
            question_id TEXT NOT NULL,
            question_json TEXT NOT NULL,
            PRIMARY KEY (exam_id, q_index),
            FOREIGN KEY (exam_id) REFERENCES exam_snapshots(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS analysis_jobs (
            id TEXT PRIMARY KEY,
            exam_id TEXT NOT NULL,
            exam_title TEXT,
            provider_profile_id TEXT NOT NULL,
            provider_name TEXT NOT NULL,
            model TEXT NOT NULL,
            mode TEXT NOT NULL,
            state TEXT NOT NULL,
            created_at TEXT NOT NULL,
            started_at TEXT,
            finished_at TEXT,
            duration_ms INTEGER,
            error_code TEXT,
            error_message TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_jobs_created ON analysis_jobs(created_at DESC);

        CREATE TABLE IF NOT EXISTS analysis_batches (
            job_id TEXT NOT NULL,
            batch_index INTEGER NOT NULL,
            state TEXT NOT NULL,
            attempt_count INTEGER NOT NULL,
            duration_ms INTEGER,
            PRIMARY KEY (job_id, batch_index),
            FOREIGN KEY (job_id) REFERENCES analysis_jobs(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS answer_items (
            job_id TEXT NOT NULL,
            question_id TEXT NOT NULL,
            question_index INTEGER NOT NULL,
            suggested_choice_id TEXT,
            suggested_answer_display TEXT,
            explanation TEXT NOT NULL,
            validation_status TEXT NOT NULL,
            warnings_json TEXT NOT NULL,
            reviewed INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (job_id, question_id),
            FOREIGN KEY (job_id) REFERENCES analysis_jobs(id) ON DELETE CASCADE
        );

        INSERT OR IGNORE INTO schema_migrations(version, applied_at)
        VALUES (1, datetime('now'));
        COMMIT;
        ",
    )
    .map_err(|e| map_sql_err("DB_MIGRATE_V1", "Lỗi migration schema v1.", e))
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> bool {
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info({table})")) else {
        return false;
    };
    let Ok(mut rows) = stmt.query([]) else {
        return false;
    };
    while let Ok(Some(row)) = rows.next() {
        if let Ok(name) = row.get::<_, String>(1)
            && name.eq_ignore_ascii_case(column)
        {
            return true;
        }
    }
    false
}

fn apply_v2(conn: &Connection) -> Result<(), GenioError> {
    for (col, ddl) in [
        (
            "shared_context_json",
            "ALTER TABLE exam_snapshots ADD COLUMN shared_context_json TEXT",
        ),
        (
            "shared_media_json",
            "ALTER TABLE exam_snapshots ADD COLUMN shared_media_json TEXT",
        ),
        (
            "game_type",
            "ALTER TABLE exam_snapshots ADD COLUMN game_type INTEGER",
        ),
        (
            "instruction",
            "ALTER TABLE exam_snapshots ADD COLUMN instruction TEXT",
        ),
    ] {
        if !table_has_column(conn, "exam_snapshots", col) {
            conn.execute(ddl, [])
                .map_err(|e| map_sql_err("DB_MIGRATE_V2", "Lỗi migration schema v2.", e))?;
        }
    }
    conn.execute(
        "INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES (2, datetime('now'))",
        [],
    )
    .map_err(|e| map_sql_err("DB_MIGRATE_V2_VER", "Lỗi ghi version migration v2.", e))?;
    Ok(())
}

fn db_save_exam_snapshot(conn: &mut Connection, s: &ExamSnapshot) -> Result<(), GenioError> {
    let tx = conn
        .transaction()
        .map_err(|e| map_sql_err("DB_TX", "Lỗi transaction lưu bài thi.", e))?;
    let source_str = serde_json::to_string(&s.source).unwrap_or_else(|_| "\"json_import\"".into());
    let warnings_json = serde_json::to_string(&s.warnings).unwrap_or_else(|_| "[]".into());
    let shared_context_json = s
        .shared_context
        .as_ref()
        .and_then(|c| serde_json::to_string(c).ok());
    let shared_media_json = if s.shared_media.is_empty() {
        None
    } else {
        serde_json::to_string(&s.shared_media).ok()
    };
    tx.execute(
        "INSERT OR REPLACE INTO exam_snapshots
        (id, source, captured_at, source_exam_id, title, question_count, warnings_json, payload_hash, schema_fingerprint, shared_context_json, shared_media_json, game_type, instruction)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            s.id.to_string(),
            source_str,
            s.captured_at.to_rfc3339(),
            s.source_exam_id,
            s.title,
            s.questions.len() as i64,
            warnings_json,
            s.payload_hash,
            s.schema_fingerprint,
            shared_context_json,
            shared_media_json,
            s.game_type,
            s.instruction,
        ],
    )
    .map_err(|e| map_sql_err("DB_SAVE_EXAM", "Lỗi lưu exam snapshot.", e))?;

    tx.execute(
        "DELETE FROM questions WHERE exam_id = ?1",
        params![s.id.to_string()],
    )
    .map_err(|e| map_sql_err("DB_CLEAR_Q", "Lỗi cập nhật câu hỏi.", e))?;

    for q in &s.questions {
        let q_json = serde_json::to_string(q).map_err(|e| GenioError::Storage {
            code: "SERIALIZE_Q".to_string(),
            user_message: "Lỗi serialize câu hỏi.".to_string(),
            technical_detail: e.to_string(),
        })?;
        tx.execute(
            "INSERT INTO questions (exam_id, q_index, question_id, question_json) VALUES (?1, ?2, ?3, ?4)",
            params![s.id.to_string(), q.index as i64, q.id, q_json],
        )
        .map_err(|e| map_sql_err("DB_SAVE_Q", "Lỗi lưu câu hỏi.", e))?;
    }

    tx.commit()
        .map_err(|e| map_sql_err("DB_COMMIT_EXAM", "Lỗi commit exam snapshot.", e))
}

fn db_find_recent_exam(
    conn: &Connection,
    payload_hash: &str,
    since: DateTime<Utc>,
) -> Result<Option<Uuid>, GenioError> {
    let row: Option<String> = conn
        .query_row(
            "SELECT id FROM exam_snapshots WHERE payload_hash = ?1 AND captured_at >= ?2 ORDER BY captured_at DESC LIMIT 1",
            params![payload_hash, since.to_rfc3339()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| map_sql_err("DB_FIND_HASH", "Lỗi kiểm tra trùng payload.", e))?;

    Ok(row.and_then(|s| Uuid::parse_str(&s).ok()))
}

type ExamSnapshotRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
);

type ResultJobRow = (
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<i64>,
);

fn db_find_latest_result_by_hash(
    conn: &Connection,
    payload_hash: &str,
) -> Result<Option<AnalysisResultRecord>, GenioError> {
    // Only reuse cached results that completed cleanly without missing/invalid answers.
    let row: Option<String> = conn
        .query_row(
            "SELECT j.id
             FROM analysis_jobs j
             JOIN exam_snapshots e ON j.exam_id = e.id
             WHERE e.payload_hash = ?1 AND j.state IN ('completed', 'Completed')
             ORDER BY j.created_at DESC
             LIMIT 1",
            params![payload_hash],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| map_sql_err("DB_FIND_RES_HASH", "Lỗi tìm kết quả đã lưu.", e))?;

    if let Some(id_str) = row
        && let Ok(job_id) = Uuid::parse_str(&id_str)
    {
        return db_load_result(conn, job_id);
    }
    Ok(None)
}

fn db_load_exam_snapshot(
    conn: &Connection,
    exam_id: Uuid,
) -> Result<Option<ExamSnapshot>, GenioError> {
    let row: Option<ExamSnapshotRow> = conn
        .query_row(
            "SELECT source, captured_at, source_exam_id, title, warnings_json, payload_hash, schema_fingerprint, shared_context_json, shared_media_json, game_type, instruction
             FROM exam_snapshots WHERE id = ?1",
            params![exam_id.to_string()],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()
        .map_err(|e| map_sql_err("DB_LOAD_EXAM", "Lỗi đọc exam snapshot.", e))?;

    let Some((
        source_s,
        captured_s,
        source_exam_id,
        title,
        warnings_s,
        payload_hash,
        schema_fp,
        shared_context_s,
        shared_media_s,
        game_type,
        instruction,
    )) = row
    else {
        return Ok(None);
    };

    let source: CaptureSource =
        serde_json::from_str(&source_s).unwrap_or(CaptureSource::JsonImport);
    let captured_at = DateTime::parse_from_rfc3339(&captured_s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    let warnings = serde_json::from_str(&warnings_s).unwrap_or_default();
    let shared_context = shared_context_s
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());
    let shared_media = shared_media_s
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();

    let mut stmt = conn
        .prepare("SELECT question_json FROM questions WHERE exam_id = ?1 ORDER BY q_index ASC")
        .map_err(|e| map_sql_err("DB_PREP_Q", "Lỗi đọc danh sách câu hỏi.", e))?;
    let mut rows = stmt
        .query(params![exam_id.to_string()])
        .map_err(|e| map_sql_err("DB_QUERY_Q", "Lỗi truy vấn câu hỏi.", e))?;
    let mut questions = Vec::new();
    while let Some(r) = rows
        .next()
        .map_err(|e| map_sql_err("DB_ROW_Q", "Lỗi đọc dòng câu hỏi.", e))?
    {
        let q_json: String = r
            .get(0)
            .map_err(|e| map_sql_err("DB_COL_Q", "Lỗi cột câu hỏi.", e))?;
        if let Ok(q) = serde_json::from_str::<Question>(&q_json) {
            questions.push(q);
        }
    }

    Ok(Some(ExamSnapshot {
        id: exam_id,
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
        schema_fingerprint: schema_fp,
    }))
}

fn db_save_job(conn: &Connection, job: &AnalysisJob) -> Result<(), GenioError> {
    let mode_s = serde_json::to_string(&job.mode).unwrap_or_else(|_| "\"explain\"".into());
    conn.execute(
        "INSERT OR REPLACE INTO analysis_jobs
        (id, exam_id, exam_title, provider_profile_id, provider_name, model, mode, state, created_at, started_at, finished_at, duration_ms, error_code, error_message)
        VALUES (?1, ?2, (SELECT title FROM exam_snapshots WHERE id = ?2), ?3, ?3, '', ?4, ?5, ?6, ?7, ?8, NULL, ?9, ?10)",
        params![
            job.id.to_string(),
            job.exam_id.to_string(),
            job.provider_profile_id,
            mode_s,
            job.state.as_str(),
            job.created_at.to_rfc3339(),
            job.started_at.map(|d| d.to_rfc3339()),
            job.finished_at.map(|d| d.to_rfc3339()),
            job.error_code,
            job.error_message,
        ],
    )
    .map_err(|e| map_sql_err("DB_SAVE_JOB", "Lỗi lưu job phân tích.", e))?;
    Ok(())
}

fn db_update_job_state(
    conn: &Connection,
    job_id: Uuid,
    state: JobState,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    error_code: Option<&str>,
    error_message: Option<&str>,
) -> Result<(), GenioError> {
    conn.execute(
        "UPDATE analysis_jobs
         SET state = ?2,
             started_at = COALESCE(?3, started_at),
             finished_at = COALESCE(?4, finished_at),
             error_code = COALESCE(?5, error_code),
             error_message = COALESCE(?6, error_message)
         WHERE id = ?1",
        params![
            job_id.to_string(),
            state.as_str(),
            started_at.map(|d| d.to_rfc3339()),
            finished_at.map(|d| d.to_rfc3339()),
            error_code,
            error_message,
        ],
    )
    .map_err(|e| map_sql_err("DB_UPDATE_JOB", "Lỗi cập nhật trạng thái job.", e))?;
    Ok(())
}

fn db_save_batch(conn: &Connection, batch: &AnalysisBatchRecord) -> Result<(), GenioError> {
    conn.execute(
        "INSERT OR REPLACE INTO analysis_batches (job_id, batch_index, state, attempt_count, duration_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            batch.job_id.to_string(),
            batch.batch_index as i64,
            batch.state.as_str(),
            batch.attempt_count as i64,
            batch.duration_ms.map(|v| v as i64),
        ],
    )
    .map_err(|e| map_sql_err("DB_SAVE_BATCH", "Lỗi lưu batch.", e))?;
    Ok(())
}

fn db_save_result(
    conn: &mut Connection,
    result: &AnalysisResultRecord,
    history_limit: usize,
) -> Result<(), GenioError> {
    let tx = conn
        .transaction()
        .map_err(|e| map_sql_err("DB_TX_RESULT", "Lỗi transaction lưu kết quả.", e))?;
    let state = if result.needs_review {
        JobState::NeedsReview
    } else {
        JobState::Completed
    };
    let mode_s = serde_json::to_string(&result.mode).unwrap_or_else(|_| "\"explain\"".into());

    tx.execute(
        "INSERT OR REPLACE INTO analysis_jobs
        (id, exam_id, exam_title, provider_profile_id, provider_name, model, mode, state, created_at, started_at, finished_at, duration_ms, error_code, error_message)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?9, ?10, NULL, NULL)",
        params![
            result.job_id.to_string(),
            result.exam_id.to_string(),
            result.exam_title,
            result.provider_profile_id,
            result.provider_name,
            result.model,
            mode_s,
            state.as_str(),
            result.created_at.to_rfc3339(),
            result.duration_ms as i64,
        ],
    )
    .map_err(|e| map_sql_err("DB_UPSERT_JOB_RES", "Lỗi lưu job kết quả.", e))?;

    tx.execute(
        "DELETE FROM answer_items WHERE job_id = ?1",
        params![result.job_id.to_string()],
    )
    .map_err(|e| map_sql_err("DB_DEL_ITEMS", "Lỗi làm mới đáp án.", e))?;

    for item in &result.items {
        let warnings_json = serde_json::to_string(&item.warnings).unwrap_or_else(|_| "[]".into());
        tx.execute(
            "INSERT INTO answer_items
            (job_id, question_id, question_index, suggested_choice_id, suggested_answer_display, explanation, validation_status, warnings_json, reviewed)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                result.job_id.to_string(),
                item.question_id,
                item.question_index as i64,
                item.suggested_choice_id,
                item.suggested_answer_display,
                item.explanation,
                item.validation_status.as_str(),
                warnings_json,
                if item.reviewed { 1 } else { 0 },
            ],
        )
        .map_err(|e| map_sql_err("DB_SAVE_ITEM", "Lỗi lưu đáp án.", e))?;
    }

    if history_limit > 0 {
        tx.execute(
            "DELETE FROM analysis_jobs WHERE id NOT IN (
                SELECT id FROM analysis_jobs ORDER BY created_at DESC LIMIT ?1
            )",
            params![history_limit as i64],
        )
        .map_err(|e| map_sql_err("DB_PRUNE_HISTORY", "Lỗi dọn lịch sử vượt giới hạn.", e))?;
    }

    tx.commit()
        .map_err(|e| map_sql_err("DB_COMMIT_RES", "Lỗi commit kết quả.", e))
}

fn db_load_result(
    conn: &Connection,
    job_id: Uuid,
) -> Result<Option<AnalysisResultRecord>, GenioError> {
    let row: Option<ResultJobRow> = conn
        .query_row(
            "SELECT exam_id, exam_title, provider_profile_id, provider_name, model, mode, state, created_at, duration_ms
             FROM analysis_jobs WHERE id = ?1",
            params![job_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .optional()
        .map_err(|e| map_sql_err("DB_LOAD_RES_JOB", "Lỗi đọc kết quả job.", e))?;

    let Some((
        exam_id_s,
        exam_title,
        provider_id,
        provider_name,
        model,
        mode_s,
        state_s,
        created_s,
        dur,
    )) = row
    else {
        return Ok(None);
    };

    let exam_id = Uuid::parse_str(&exam_id_s).unwrap_or_else(|_| Uuid::nil());
    let mode: AnalysisMode = serde_json::from_str(&mode_s).unwrap_or(AnalysisMode::Explain);
    let created_at = DateTime::parse_from_rfc3339(&created_s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());

    let mut stmt = conn
        .prepare(
            "SELECT question_id, question_index, suggested_choice_id, suggested_answer_display, explanation, validation_status, warnings_json, reviewed
             FROM answer_items WHERE job_id = ?1 ORDER BY question_index ASC",
        )
        .map_err(|e| map_sql_err("DB_PREP_ITEMS", "Lỗi đọc danh sách đáp án.", e))?;

    let mut rows = stmt
        .query(params![job_id.to_string()])
        .map_err(|e| map_sql_err("DB_QUERY_ITEMS", "Lỗi truy vấn đáp án.", e))?;

    let mut items = Vec::new();
    while let Some(r) = rows
        .next()
        .map_err(|e| map_sql_err("DB_NEXT_ITEM", "Lỗi đọc dòng đáp án.", e))?
    {
        let status_s: String = r.get(5).unwrap_or_default();
        let validation_status = match status_s.as_str() {
            "valid" => ValidationStatus::Valid,
            "ambiguous" => ValidationStatus::Ambiguous,
            "invalid" => ValidationStatus::Invalid,
            "duplicate" => ValidationStatus::Duplicate,
            _ => ValidationStatus::Missing,
        };
        let warnings_s: String = r.get(6).unwrap_or_else(|_| "[]".to_string());
        let warnings = serde_json::from_str(&warnings_s).unwrap_or_default();
        let suggested_answer_display: Option<String> = r.get(3).ok();
        let pairs = suggested_answer_display
            .as_deref()
            .map(parse_matching_pairs)
            .unwrap_or_default();

        items.push(ValidatedAnswerItem {
            question_id: r.get(0).unwrap_or_default(),
            question_index: r.get::<_, i64>(1).unwrap_or(0) as usize,
            suggested_choice_id: r.get(2).ok(),
            suggested_answer_display,
            explanation: r.get(4).unwrap_or_default(),
            validation_status,
            pairs,
            warnings,
            reviewed: r.get::<_, i64>(7).unwrap_or(0) != 0,
        });
    }

    Ok(Some(AnalysisResultRecord {
        job_id,
        exam_id,
        exam_title,
        provider_profile_id: provider_id,
        provider_name,
        model,
        mode,
        created_at,
        duration_ms: dur.unwrap_or(0) as u64,
        items,
        needs_review: state_s == "needs_review",
    }))
}

fn db_query_history(conn: &Connection, q: &HistoryQuery) -> Result<Vec<JobSummary>, GenioError> {
    let order = if q.newest_first { "DESC" } else { "ASC" };
    let has_in_memory_filter = !q.search.trim().is_empty()
        || q.state_filter.is_some()
        || q.provider_filter.as_deref().is_some_and(|p| !p.is_empty());

    let (sql, sql_limit, sql_offset) = if has_in_memory_filter {
        (
            format!(
                "SELECT id, exam_id, exam_title, provider_profile_id, provider_name, mode, state, created_at, duration_ms
                 FROM analysis_jobs
                 ORDER BY created_at {order}
                 LIMIT ?1 OFFSET ?2"
            ),
            2000i64,
            0i64,
        )
    } else {
        (
            format!(
                "SELECT id, exam_id, exam_title, provider_profile_id, provider_name, mode, state, created_at, duration_ms
                 FROM analysis_jobs
                 ORDER BY created_at {order}
                 LIMIT ?1 OFFSET ?2"
            ),
            q.limit.max(1) as i64,
            q.offset as i64,
        )
    };
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| map_sql_err("DB_PREP_HIST", "Lỗi truy vấn lịch sử.", e))?;
    let mut rows = stmt
        .query(params![sql_limit, sql_offset])
        .map_err(|e| map_sql_err("DB_QUERY_HIST", "Lỗi đọc lịch sử.", e))?;

    let search_lower = q.search.trim().to_ascii_lowercase();
    let mut matched_idx = 0usize;
    let mut out = Vec::new();
    while let Some(r) = rows
        .next()
        .map_err(|e| map_sql_err("DB_NEXT_HIST", "Lỗi duyệt lịch sử.", e))?
    {
        let id_s: String = r.get(0).unwrap_or_default();
        let exam_s: String = r.get(1).unwrap_or_default();
        let exam_title: Option<String> = r.get(2).ok();
        let provider_id: String = r.get(3).unwrap_or_default();
        let provider_name: String = r.get(4).unwrap_or_default();
        let mode_s: String = r.get(5).unwrap_or_default();
        let state_s: String = r.get(6).unwrap_or_default();
        let created_s: String = r.get(7).unwrap_or_default();
        let duration_ms: Option<i64> = r.get(8).ok();

        let state = parse_job_state(&state_s);
        if let Some(filter_state) = q.state_filter
            && state != filter_state
        {
            continue;
        }
        if let Some(ref filter_prov) = q.provider_filter
            && !filter_prov.is_empty()
            && &provider_id != filter_prov
        {
            continue;
        }
        if !search_lower.is_empty() {
            let title_match = exam_title
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase()
                .contains(&search_lower);
            let id_match = id_s.to_ascii_lowercase().contains(&search_lower);
            let prov_match = provider_name.to_ascii_lowercase().contains(&search_lower);
            if !title_match && !id_match && !prov_match {
                continue;
            }
        }

        if has_in_memory_filter {
            if matched_idx < q.offset {
                matched_idx += 1;
                continue;
            }
            if out.len() >= q.limit.max(1) {
                break;
            }
            matched_idx += 1;
        }

        out.push(JobSummary {
            job_id: Uuid::parse_str(&id_s).unwrap_or_else(|_| Uuid::nil()),
            exam_id: Uuid::parse_str(&exam_s).unwrap_or_else(|_| Uuid::nil()),
            exam_title,
            provider_profile_id: provider_id,
            provider_name,
            mode: serde_json::from_str(&mode_s).unwrap_or(AnalysisMode::Explain),
            state,
            created_at: DateTime::parse_from_rfc3339(&created_s)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            duration_ms: duration_ms.map(|v| v as u64),
        });
    }

    Ok(out)
}

fn parse_job_state(s: &str) -> JobState {
    match s {
        "created" => JobState::Created,
        "queued" => JobState::Queued,
        "validating_input" => JobState::ValidatingInput,
        "preparing_request" => JobState::PreparingRequest,
        "sending" => JobState::Sending,
        "streaming" => JobState::Streaming,
        "waiting_retry" => JobState::WaitingRetry,
        "parsing_output" => JobState::ParsingOutput,
        "validating_output" => JobState::ValidatingOutput,
        "persisting" => JobState::Persisting,
        "completed" => JobState::Completed,
        "needs_review" => JobState::NeedsReview,
        "failed" => JobState::Failed,
        "cancelled" => JobState::Cancelled,
        _ => JobState::Interrupted,
    }
}

fn db_mark_reviewed(
    conn: &Connection,
    job_id: Uuid,
    question_id: &str,
    reviewed: bool,
) -> Result<(), GenioError> {
    conn.execute(
        "UPDATE answer_items SET reviewed = ?3 WHERE job_id = ?1 AND question_id = ?2",
        params![
            job_id.to_string(),
            question_id,
            if reviewed { 1 } else { 0 }
        ],
    )
    .map_err(|e| map_sql_err("DB_MARK_REVIEWED", "Lỗi đánh dấu đã kiểm tra.", e))?;
    Ok(())
}

fn db_delete_job(conn: &mut Connection, job_id: Uuid) -> Result<(), GenioError> {
    let tx = conn
        .transaction()
        .map_err(|e| map_sql_err("DB_TX_DEL", "Lỗi transaction xóa job.", e))?;
    tx.execute(
        "DELETE FROM analysis_jobs WHERE id = ?1",
        params![job_id.to_string()],
    )
    .map_err(|e| map_sql_err("DB_DEL_JOB", "Lỗi xóa job.", e))?;
    tx.commit()
        .map_err(|e| map_sql_err("DB_COMMIT_DEL", "Lỗi commit xóa job.", e))
}

fn db_delete_jobs_batch(conn: &mut Connection, job_ids: &[Uuid]) -> Result<usize, GenioError> {
    let tx = conn
        .transaction()
        .map_err(|e| map_sql_err("DB_TX_DEL_BATCH", "Lỗi transaction xóa nhiều job.", e))?;
    let mut deleted = 0usize;
    for id in job_ids {
        deleted += tx
            .execute(
                "DELETE FROM analysis_jobs WHERE id = ?1",
                params![id.to_string()],
            )
            .map_err(|e| map_sql_err("DB_DEL_JOB_BATCH", "Lỗi xóa job.", e))?;
    }
    tx.commit()
        .map_err(|e| map_sql_err("DB_COMMIT_DEL_BATCH", "Lỗi commit xóa nhiều job.", e))?;
    Ok(deleted)
}

fn db_clear_history(conn: &mut Connection) -> Result<usize, GenioError> {
    let tx = conn
        .transaction()
        .map_err(|e| map_sql_err("DB_TX_CLEAR", "Lỗi transaction xóa lịch sử.", e))?;
    let count = tx
        .execute("DELETE FROM analysis_jobs", [])
        .map_err(|e| map_sql_err("DB_CLEAR_JOBS", "Lỗi xóa toàn bộ lịch sử.", e))?;
    tx.execute("DELETE FROM exam_snapshots", [])
        .map_err(|e| map_sql_err("DB_CLEAR_EXAMS", "Lỗi xóa exam snapshots.", e))?;
    tx.commit()
        .map_err(|e| map_sql_err("DB_COMMIT_CLEAR", "Lỗi commit xóa lịch sử.", e))?;
    Ok(count)
}

fn db_recover_interrupted(conn: &Connection) -> Result<usize, GenioError> {
    let changed = conn
        .execute(
            "UPDATE analysis_jobs
             SET state = 'interrupted',
                 finished_at = COALESCE(finished_at, datetime('now')),
                 error_code = COALESCE(error_code, 'APP_INTERRUPTED'),
                 error_message = COALESCE(error_message, 'Tiến trình bị gián đoạn trước khi hoàn tất.')
             WHERE state IN ('queued','validating_input','preparing_request','sending','streaming','waiting_retry','parsing_output','validating_output','persisting')",
            [],
        )
        .map_err(|e| map_sql_err("DB_RECOVER_JOBS", "Lỗi khôi phục job gián đoạn.", e))?;
    Ok(changed)
}

pub fn export_result_csv(record: &AnalysisResultRecord) -> String {
    let mut out = String::from(
        "question_index,question_id,suggested_answer,validation_status,reviewed,explanation\n",
    );
    for item in &record.items {
        let ans = csv_escape(item.suggested_answer_display.as_deref().unwrap_or(""));
        let exp = csv_escape(&item.explanation);
        let qid = csv_escape(&item.question_id);
        out.push_str(&format!(
            "{},{},{},{},{},{}\n",
            item.question_index + 1,
            qid,
            ans,
            item.validation_status.as_str(),
            item.reviewed,
            exp
        ));
    }
    out
}

fn csv_escape(s: &str) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    format!("\"{}\"", clean.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use genio_domain::{ContentBlock, Question, SafeMetadata};

    #[tokio::test]
    async fn storage_actor_migrations_save_recover_and_clear() {
        let dir = std::env::temp_dir().join(format!("genio_storage_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("genio.db");

        let store = StorageHandle::open(db_path.clone()).unwrap();

        let exam_id = Uuid::new_v4();
        let snapshot = ExamSnapshot {
            id: exam_id,
            source: CaptureSource::JsonImport,
            captured_at: Utc::now(),
            source_exam_id: Some("EX-1".into()),
            title: Some("Sample Exam".into()),
            shared_context: Some(ContentBlock::PlainText("Shared reading passage".into())),
            shared_media: vec![],
            game_type: Some(1),
            instruction: Some("Read carefully".into()),
            questions: vec![Question {
                id: "q1".into(),
                index: 0,
                kind: None,
                format: None,
                description: None,
                prompt: ContentBlock::PlainText("Hello?".into()),
                media: vec![],
                choices: vec![],
                points: Some(10.0),
                source_metadata: SafeMetadata::default(),
            }],
            warnings: vec![],
            payload_hash: "hash123".into(),
            schema_fingerprint: "fp123".into(),
        };
        store.save_exam_snapshot(snapshot).await.unwrap();

        let loaded = store.load_exam_snapshot(exam_id).await.unwrap().unwrap();
        assert_eq!(loaded.questions.len(), 1);
        assert_eq!(
            loaded.shared_context_text().as_deref(),
            Some("Shared reading passage")
        );
        assert_eq!(loaded.game_type, Some(1));
        assert_eq!(loaded.instruction.as_deref(), Some("Read carefully"));

        // Simulate active job interrupted before restart
        let job_id = Uuid::new_v4();
        store
            .save_job(AnalysisJob {
                id: job_id,
                exam_id,
                provider_profile_id: "p1".into(),
                mode: AnalysisMode::Explain,
                state: JobState::Sending,
                created_at: Utc::now(),
                started_at: Some(Utc::now()),
                finished_at: None,
                error_code: None,
                error_message: None,
            })
            .await
            .unwrap();

        store.shutdown().await;

        // Reopen and verify Interrupted recovery
        let store2 = StorageHandle::open(db_path.clone()).unwrap();
        let recovered = store2.recover_interrupted_jobs().await.unwrap();
        assert_eq!(recovered, 1);

        let history = store2.query_history(HistoryQuery::default()).await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].state, JobState::Interrupted);

        let cleared = store2.clear_history().await.unwrap();
        assert_eq!(cleared, 1);
        store2.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn online_backup_preserves_data_and_corrupt_db_is_quarantined() {
        let dir = std::env::temp_dir().join(format!("genio_backup_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("genio.db");
        let backup_path = dir.join("genio.bak.db");

        let store = StorageHandle::open(db_path.clone()).unwrap();
        let exam_id = Uuid::new_v4();
        store
            .save_exam_snapshot(ExamSnapshot {
                id: exam_id,
                source: CaptureSource::JsonImport,
                captured_at: Utc::now(),
                source_exam_id: Some("BK-1".into()),
                title: Some("Backup Exam".into()),
                shared_context: None,
                shared_media: vec![],
                game_type: None,
                instruction: None,
                questions: vec![],
                warnings: vec![],
                payload_hash: "bkhash".into(),
                schema_fingerprint: "bkfp".into(),
            })
            .await
            .unwrap();

        store.backup_to(backup_path.clone()).await.unwrap();
        store.shutdown().await;

        let restored = StorageHandle::open(backup_path.clone()).unwrap();
        let loaded = restored.load_exam_snapshot(exam_id).await.unwrap().unwrap();
        assert_eq!(loaded.title.as_deref(), Some("Backup Exam"));
        restored.shutdown().await;

        // Corrupt database must be preserved as *.corrupt-* rather than silently deleted
        let corrupt_db = dir.join("corrupt.db");
        std::fs::write(&corrupt_db, b"not a valid sqlite database header").unwrap();
        assert!(StorageHandle::open(corrupt_db.clone()).is_err());
        let has_backup = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("corrupt-"));
        assert!(has_backup);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn history_query_paginates_cleanly() {
        let dir = std::env::temp_dir().join(format!("genio_page_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("genio.db");
        let store = StorageHandle::open(db_path).unwrap();

        for i in 0..5 {
            let exam_id = Uuid::new_v4();
            store
                .save_exam_snapshot(ExamSnapshot {
                    id: exam_id,
                    source: CaptureSource::JsonImport,
                    captured_at: Utc::now(),
                    source_exam_id: Some(format!("E-{i}")),
                    title: Some(format!("Exam {i}")),
                    shared_context: None,
                    shared_media: vec![],
                    game_type: None,
                    instruction: None,
                    questions: vec![],
                    warnings: vec![],
                    payload_hash: format!("hash-{i}"),
                    schema_fingerprint: "fp".into(),
                })
                .await
                .unwrap();
            store
                .save_job(AnalysisJob {
                    id: Uuid::new_v4(),
                    exam_id,
                    provider_profile_id: "p1".into(),
                    mode: AnalysisMode::QuickAnswer,
                    state: JobState::Completed,
                    created_at: Utc::now() + chrono::Duration::seconds(i),
                    started_at: None,
                    finished_at: None,
                    error_code: None,
                    error_message: None,
                })
                .await
                .unwrap();
        }

        let page1 = store
            .query_history(HistoryQuery {
                limit: 2,
                offset: 0,
                ..Default::default()
            })
            .await
            .unwrap();
        let page2 = store
            .query_history(HistoryQuery {
                limit: 2,
                offset: 2,
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(page1.len(), 2);
        assert_eq!(page2.len(), 2);
        assert_ne!(page1[0].job_id, page2[0].job_id);

        store.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn migrates_v1_database_to_v2_and_skips_caching_needs_review_results() {
        let dir = std::env::temp_dir().join(format!("genio_mig_v2_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("genio.db");

        // Create a legacy v1 schema database directly
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
                 CREATE TABLE exam_snapshots (
                    id TEXT PRIMARY KEY,
                    source TEXT NOT NULL,
                    captured_at TEXT NOT NULL,
                    source_exam_id TEXT,
                    title TEXT,
                    question_count INTEGER NOT NULL,
                    warnings_json TEXT NOT NULL,
                    payload_hash TEXT NOT NULL,
                    schema_fingerprint TEXT NOT NULL
                 );
                 CREATE TABLE questions (
                    exam_id TEXT NOT NULL,
                    q_index INTEGER NOT NULL,
                    question_id TEXT NOT NULL,
                    question_json TEXT NOT NULL,
                    PRIMARY KEY (exam_id, q_index)
                 );
                 CREATE TABLE analysis_jobs (
                    id TEXT PRIMARY KEY,
                    exam_id TEXT NOT NULL,
                    exam_title TEXT,
                    provider_profile_id TEXT NOT NULL,
                    provider_name TEXT NOT NULL,
                    model TEXT NOT NULL,
                    mode TEXT NOT NULL,
                    state TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    started_at TEXT,
                    finished_at TEXT,
                    duration_ms INTEGER,
                    error_code TEXT,
                    error_message TEXT
                 );
                 CREATE TABLE analysis_batches (
                    job_id TEXT NOT NULL,
                    batch_index INTEGER NOT NULL,
                    state TEXT NOT NULL,
                    attempt_count INTEGER NOT NULL,
                    duration_ms INTEGER,
                    PRIMARY KEY (job_id, batch_index)
                 );
                 CREATE TABLE answer_items (
                    job_id TEXT NOT NULL,
                    question_id TEXT NOT NULL,
                    question_index INTEGER NOT NULL,
                    suggested_choice_id TEXT,
                    suggested_answer_display TEXT,
                    explanation TEXT NOT NULL,
                    validation_status TEXT NOT NULL,
                    warnings_json TEXT NOT NULL,
                    reviewed INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (job_id, question_id)
                 );
                 INSERT INTO schema_migrations(version, applied_at) VALUES (1, datetime('now'));",
            )
            .unwrap();
        }

        let store = StorageHandle::open(db_path).unwrap();
        let exam_id = Uuid::new_v4();
        store
            .save_exam_snapshot(ExamSnapshot {
                id: exam_id,
                source: CaptureSource::BrowserCdp,
                captured_at: Utc::now(),
                source_exam_id: Some("V2-TEST".into()),
                title: Some("Reading Round".into()),
                shared_context: Some(ContentBlock::PlainText("Passage body".into())),
                shared_media: vec![],
                game_type: Some(1),
                instruction: None,
                questions: vec![],
                warnings: vec![],
                payload_hash: "hash-v2".into(),
                schema_fingerprint: "fp-v2".into(),
            })
            .await
            .unwrap();

        let loaded = store.load_exam_snapshot(exam_id).await.unwrap().unwrap();
        assert_eq!(
            loaded.shared_context_text().as_deref(),
            Some("Passage body")
        );

        // Save a broken needs_review result; cache lookup by hash must NOT return it
        store
            .save_result(
                AnalysisResultRecord {
                    job_id: Uuid::new_v4(),
                    exam_id,
                    exam_title: Some("Reading Round".into()),
                    provider_profile_id: "p1".into(),
                    provider_name: "Gemini".into(),
                    model: "gemini-3.5-flash-lite".into(),
                    mode: AnalysisMode::Explain,
                    created_at: Utc::now(),
                    duration_ms: 500,
                    items: vec![ValidatedAnswerItem {
                        question_id: "q1".into(),
                        question_index: 0,
                        suggested_choice_id: None,
                        suggested_answer_display: None,
                        explanation: String::new(),
                        validation_status: ValidationStatus::Invalid,
                        pairs: vec![],
                        warnings: vec!["bad".into()],
                        reviewed: false,
                    }],
                    needs_review: true,
                },
                50,
            )
            .await
            .unwrap();

        assert!(
            store
                .find_latest_result_by_payload_hash("hash-v2".into())
                .await
                .unwrap()
                .is_none()
        );

        store.shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
