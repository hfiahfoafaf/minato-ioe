use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use thiserror::Error;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Holds sensitive credential material in memory.
/// Intentionally does NOT implement Serialize or reveal contents in Debug/Display.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("Secret not found for reference: {0}")]
    NotFound(String),
    #[error("Invalid secret reference: {0}")]
    InvalidReference(String),
    #[error("Secure key storage is unavailable or locked: {0}")]
    Unavailable(String),
    #[error("Credential vault backend error: {0}")]
    Backend(String),
}

impl SecretError {
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

pub trait SecretStore: Send + Sync {
    fn set(&self, reference: &str, secret: SecretString) -> Result<(), SecretError>;
    fn get(&self, reference: &str) -> Result<SecretString, SecretError>;
    fn delete(&self, reference: &str) -> Result<(), SecretError>;
    fn exists(&self, reference: &str) -> Result<bool, SecretError>;

    /// Verifies that the OS credential service is reachable and unlocked without storing secrets.
    fn health_check(&self) -> Result<(), SecretError> {
        match self.exists("genio/healthcheck/probe") {
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn backend_label(&self) -> &'static str {
        "Secure Key Storage"
    }
}

const SERVICE_NAME: &str = "MinatoIOE.Desktop.Secrets";

fn validate_ref(reference: &str) -> Result<(), SecretError> {
    if reference.trim().is_empty() || reference.contains(['\r', '\n']) {
        return Err(SecretError::InvalidReference(
            "reference must be non-empty and single-line".to_string(),
        ));
    }
    Ok(())
}

fn map_keyring_error(err: keyring::Error, reference: &str) -> SecretError {
    match err {
        keyring::Error::NoEntry => SecretError::NotFound(reference.to_string()),
        keyring::Error::NoStorageAccess(inner) => SecretError::Unavailable(inner.to_string()),
        keyring::Error::PlatformFailure(inner) => SecretError::Unavailable(inner.to_string()),
        other => SecretError::Backend(other.to_string()),
    }
}

fn keyring_set(reference: &str, secret: SecretString) -> Result<(), SecretError> {
    validate_ref(reference)?;
    let entry = keyring::Entry::new(SERVICE_NAME, reference)
        .map_err(|e| map_keyring_error(e, reference))?;
    entry
        .set_password(secret.expose())
        .map_err(|e| map_keyring_error(e, reference))
}

fn keyring_get(reference: &str) -> Result<SecretString, SecretError> {
    validate_ref(reference)?;
    let entry = keyring::Entry::new(SERVICE_NAME, reference)
        .map_err(|e| map_keyring_error(e, reference))?;
    entry
        .get_password()
        .map(SecretString::new)
        .map_err(|e| map_keyring_error(e, reference))
}

fn keyring_delete(reference: &str) -> Result<(), SecretError> {
    validate_ref(reference)?;
    let entry = keyring::Entry::new(SERVICE_NAME, reference)
        .map_err(|e| map_keyring_error(e, reference))?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(map_keyring_error(e, reference)),
    }
}

fn keyring_exists(reference: &str) -> Result<bool, SecretError> {
    match keyring_get(reference) {
        Ok(_) => Ok(true),
        Err(SecretError::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Windows Credential Manager backed secret store via `keyring`.
#[derive(Debug, Default)]
pub struct WindowsCredentialStore;

impl WindowsCredentialStore {
    pub fn new() -> Self {
        Self
    }
}

impl SecretStore for WindowsCredentialStore {
    fn set(&self, reference: &str, secret: SecretString) -> Result<(), SecretError> {
        keyring_set(reference, secret)
    }

    fn get(&self, reference: &str) -> Result<SecretString, SecretError> {
        keyring_get(reference)
    }

    fn delete(&self, reference: &str) -> Result<(), SecretError> {
        keyring_delete(reference)
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        keyring_exists(reference)
    }

    fn backend_label(&self) -> &'static str {
        "Windows Credential Manager"
    }
}

/// Linux Secret Service (D-Bus / GNOME Keyring / KWallet) backed secret store via `keyring`.
/// Never falls back silently to plaintext files.
#[derive(Debug, Default)]
pub struct LinuxSecretServiceStore;

impl LinuxSecretServiceStore {
    pub fn new() -> Self {
        Self
    }
}

impl SecretStore for LinuxSecretServiceStore {
    fn set(&self, reference: &str, secret: SecretString) -> Result<(), SecretError> {
        keyring_set(reference, secret)
    }

    fn get(&self, reference: &str) -> Result<SecretString, SecretError> {
        keyring_get(reference)
    }

    fn delete(&self, reference: &str) -> Result<(), SecretError> {
        keyring_delete(reference)
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        keyring_exists(reference)
    }

    fn backend_label(&self) -> &'static str {
        "Linux Secret Service (Keyring)"
    }
}

/// Returns the platform-appropriate OS-native secret store (never plaintext).
pub fn create_default_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(target_os = "windows")]
    {
        Arc::new(WindowsCredentialStore::new())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(LinuxSecretServiceStore::new())
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Arc::new(UnavailableSecretStore::new(
            "No native credential vault backend configured for this OS",
        ))
    }
}

/// Deterministic unavailable store for unsupported OSes and degraded-state testing.
#[derive(Debug, Clone)]
pub struct UnavailableSecretStore {
    reason: String,
}

impl UnavailableSecretStore {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl SecretStore for UnavailableSecretStore {
    fn set(&self, reference: &str, _secret: SecretString) -> Result<(), SecretError> {
        validate_ref(reference)?;
        Err(SecretError::Unavailable(self.reason.clone()))
    }

    fn get(&self, reference: &str) -> Result<SecretString, SecretError> {
        validate_ref(reference)?;
        Err(SecretError::Unavailable(self.reason.clone()))
    }

    fn delete(&self, reference: &str) -> Result<(), SecretError> {
        validate_ref(reference)?;
        Err(SecretError::Unavailable(self.reason.clone()))
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        validate_ref(reference)?;
        Err(SecretError::Unavailable(self.reason.clone()))
    }

    fn backend_label(&self) -> &'static str {
        "Unavailable"
    }
}

/// Thread-safe in-memory SecretStore strictly for tests and `--ci-smoke` isolation.
/// Never used as a silent production fallback.
#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    map: Mutex<HashMap<String, SecretString>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for InMemorySecretStore {
    fn set(&self, reference: &str, secret: SecretString) -> Result<(), SecretError> {
        validate_ref(reference)?;
        let mut guard = self
            .map
            .lock()
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        guard.insert(reference.to_string(), secret);
        Ok(())
    }

    fn get(&self, reference: &str) -> Result<SecretString, SecretError> {
        validate_ref(reference)?;
        let guard = self
            .map
            .lock()
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        guard
            .get(reference)
            .cloned()
            .ok_or_else(|| SecretError::NotFound(reference.to_string()))
    }

    fn delete(&self, reference: &str) -> Result<(), SecretError> {
        validate_ref(reference)?;
        let mut guard = self
            .map
            .lock()
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        guard.remove(reference);
        Ok(())
    }

    fn exists(&self, reference: &str) -> Result<bool, SecretError> {
        validate_ref(reference)?;
        let guard = self
            .map
            .lock()
            .map_err(|e| SecretError::Backend(e.to_string()))?;
        Ok(guard.contains_key(reference))
    }

    fn backend_label(&self) -> &'static str {
        "In-Memory (Test/Smoke)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_string_debug_does_not_leak() {
        let secret = SecretString::new("super-secret-value-123");
        let dbg = format!("{secret:?}");
        assert_eq!(dbg, "SecretString([REDACTED])");
        assert!(!dbg.contains("super-secret-value-123"));
    }

    #[test]
    fn in_memory_store_roundtrip_and_delete() {
        let store = InMemorySecretStore::new();
        assert!(store.health_check().is_ok());
        assert!(!store.exists("genio/provider/test").unwrap());
        store
            .set("genio/provider/test", SecretString::new("abc-123"))
            .unwrap();
        assert!(store.exists("genio/provider/test").unwrap());
        assert_eq!(
            store.get("genio/provider/test").unwrap().expose(),
            "abc-123"
        );
        store.delete("genio/provider/test").unwrap();
        assert!(!store.exists("genio/provider/test").unwrap());
    }

    #[test]
    fn unavailable_store_reports_recoverable_unavailable_error() {
        let store = UnavailableSecretStore::new("keyring locked");
        let err = store.health_check().unwrap_err();
        assert!(err.is_unavailable());
        assert!(err.to_string().contains("keyring locked"));
        assert!(
            store
                .set("genio/provider/a", SecretString::new("x"))
                .unwrap_err()
                .is_unavailable()
        );
    }

    #[test]
    fn maps_keyring_storage_access_and_platform_errors_to_unavailable() {
        let err1 = map_keyring_error(
            keyring::Error::NoStorageAccess(Box::new(std::io::Error::other("locked"))),
            "ref",
        );
        assert!(err1.is_unavailable());

        let err2 = map_keyring_error(
            keyring::Error::PlatformFailure(Box::new(std::io::Error::other("no dbus"))),
            "ref",
        );
        assert!(err2.is_unavailable());

        let err3 = map_keyring_error(keyring::Error::NoEntry, "ref");
        assert!(matches!(err3, SecretError::NotFound(_)));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_credential_store_smoke_test() {
        let store = WindowsCredentialStore::new();
        let test_ref = "genio/ci/smoke-test-key";
        let _ = store.delete(test_ref);
        assert!(!store.exists(test_ref).unwrap());
        store
            .set(test_ref, SecretString::new("ci-smoke-secret-value"))
            .unwrap();
        assert!(store.exists(test_ref).unwrap());
        assert_eq!(
            store.get(test_ref).unwrap().expose(),
            "ci-smoke-secret-value"
        );
        store.delete(test_ref).unwrap();
        assert!(!store.exists(test_ref).unwrap());
    }
}
