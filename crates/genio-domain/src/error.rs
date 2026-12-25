use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorAction {
    None,
    OpenProviders,
    OpenCapture,
    OpenSettings,
    OpenDiagnostics,
    Retry,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorDetails {
    pub code: String,
    pub user_message: String,
    pub technical_detail: String,
    pub retryable: bool,
    pub action: ErrorAction,
}

#[derive(Debug, Error)]
pub enum GenioError {
    #[error("Config error ({code}): {user_message}")]
    Config {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Secret error ({code}): {user_message}")]
    Secret {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Capture error ({code}): {user_message}")]
    Capture {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Parse error ({code}): {user_message}")]
    Parse {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Provider error ({code}): {user_message}")]
    Provider {
        code: String,
        user_message: String,
        technical_detail: String,
        retryable: bool,
    },

    #[error("Validation error ({code}): {user_message}")]
    Validation {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Storage error ({code}): {user_message}")]
    Storage {
        code: String,
        user_message: String,
        technical_detail: String,
    },

    #[error("Internal error ({code}): {user_message}")]
    Internal {
        code: String,
        user_message: String,
        technical_detail: String,
    },
}

impl GenioError {
    pub fn details(&self) -> ErrorDetails {
        match self {
            Self::Config {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenSettings,
            },
            Self::Secret {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenProviders,
            },
            Self::Capture {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: true,
                action: ErrorAction::OpenCapture,
            },
            Self::Parse {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenCapture,
            },
            Self::Provider {
                code,
                user_message,
                technical_detail,
                retryable,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: *retryable,
                action: ErrorAction::OpenProviders,
            },
            Self::Validation {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenDiagnostics,
            },
            Self::Storage {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenDiagnostics,
            },
            Self::Internal {
                code,
                user_message,
                technical_detail,
            } => ErrorDetails {
                code: code.clone(),
                user_message: user_message.clone(),
                technical_detail: technical_detail.clone(),
                retryable: false,
                action: ErrorAction::OpenDiagnostics,
            },
        }
    }
}
