pub mod autostart;
pub mod browser_discovery;
pub mod clipboard;
pub mod instance_lock;
pub mod paths;
pub mod process;
pub mod secret_store;

use std::sync::Arc;

use genio_secrets::SecretStore;
use thiserror::Error;

pub use autostart::{is_autostart_enabled, set_autostart};
pub use browser_discovery::{
    BrowserCandidate, BrowserKind, BrowserProtocol, discover_installed_browsers,
    validate_custom_browser_executable,
};
pub use clipboard::{read_clipboard_text, sanitize_pasted_api_key};
pub use instance_lock::{
    SingleInstanceGuard, acquire_single_instance_lock, acquire_single_instance_lock_at,
};
pub use paths::{AppPaths, set_private_dir_permissions, set_private_file_permissions};
pub use process::{configure_isolated_process_group, terminate_child_tree};
pub use secret_store::create_platform_secret_store;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("Another Minato IOE instance is already running.")]
    AlreadyRunning,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Platform operation failed: {0}")]
    Message(String),
}

pub trait PlatformServices: Send + Sync {
    fn app_paths(&self) -> &AppPaths;
    fn create_secret_store(&self) -> Arc<dyn SecretStore>;
    fn discover_browsers(&self) -> Result<Vec<BrowserCandidate>, PlatformError>;
}

#[derive(Debug, Clone)]
pub struct DefaultPlatformServices {
    paths: AppPaths,
}

impl DefaultPlatformServices {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }

    pub fn for_current_platform() -> Self {
        Self {
            paths: AppPaths::default_for_current_platform(),
        }
    }
}

impl PlatformServices for DefaultPlatformServices {
    fn app_paths(&self) -> &AppPaths {
        &self.paths
    }

    fn create_secret_store(&self) -> Arc<dyn SecretStore> {
        create_platform_secret_store()
    }

    fn discover_browsers(&self) -> Result<Vec<BrowserCandidate>, PlatformError> {
        Ok(discover_installed_browsers())
    }
}

/// Returns a short runtime session summary (OS, desktop, X11/Wayland) for diagnostics.
pub fn runtime_environment_summary() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string());
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".to_string());
    format!("os={os} arch={arch} desktop={desktop} session={session}")
}
