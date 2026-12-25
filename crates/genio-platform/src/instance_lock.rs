use std::path::Path;

use crate::PlatformError;

pub struct SingleInstanceGuard {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    _lock_file: std::fs::File,
}

// Safety: Windows Mutex HANDLE or Unix locked File is safe to hold until process exit.
unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            if !self.handle.is_null() {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = self._lock_file.unlock();
        }
    }
}

pub fn acquire_single_instance_lock() -> Result<SingleInstanceGuard, PlatformError> {
    #[cfg(windows)]
    {
        acquire_windows_mutex()
    }
    #[cfg(not(windows))]
    {
        let paths = crate::paths::AppPaths::default_for_current_platform();
        acquire_single_instance_lock_at(&paths.lock_file())
    }
}

pub fn acquire_single_instance_lock_at(
    lock_path: &Path,
) -> Result<SingleInstanceGuard, PlatformError> {
    #[cfg(windows)]
    {
        let _ = lock_path;
        acquire_windows_mutex()
    }
    #[cfg(not(windows))]
    {
        use std::fs::{OpenOptions, TryLockError};
        use std::io::Write;

        use crate::paths::{set_private_dir_permissions, set_private_file_permissions};

        if let Some(parent) = lock_path.parent() {
            std::fs::create_dir_all(parent)?;
            let _ = set_private_dir_permissions(parent);
        }

        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)?;
        let _ = set_private_file_permissions(lock_path);

        match file.try_lock() {
            Ok(()) => {
                let _ = file.set_len(0);
                let _ = writeln!(file, "{}", std::process::id());
                let _ = file.sync_data();
                Ok(SingleInstanceGuard { _lock_file: file })
            }
            Err(TryLockError::WouldBlock) => Err(PlatformError::AlreadyRunning),
            Err(TryLockError::Error(err)) => Err(PlatformError::Io(err)),
        }
    }
}

#[cfg(windows)]
fn acquire_windows_mutex() -> Result<SingleInstanceGuard, PlatformError> {
    unsafe {
        use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name: Vec<u16> = "Local\\MinatoIOE_Desktop_SingleInstance_Mutex\0"
            .encode_utf16()
            .collect();
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(PlatformError::Message(
                "Could not create single-instance mutex.".to_string(),
            ));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            windows_sys::Win32::Foundation::CloseHandle(handle);
            return Err(PlatformError::AlreadyRunning);
        }
        Ok(SingleInstanceGuard { handle })
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn unix_lock_blocks_second_holder_and_releases_on_drop() {
        let dir = std::env::temp_dir().join(format!("genio_lock_{}", uuid::Uuid::new_v4()));
        let lock_path = dir.join("genio.lock");

        let guard1 = acquire_single_instance_lock_at(&lock_path).unwrap();
        let second = acquire_single_instance_lock_at(&lock_path);
        assert!(matches!(second, Err(PlatformError::AlreadyRunning)));

        drop(guard1);

        let guard2 = acquire_single_instance_lock_at(&lock_path).unwrap();
        drop(guard2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_lock_file_without_active_flock_does_not_block_launch() {
        let dir = std::env::temp_dir().join(format!("genio_stale_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join("genio.lock");
        std::fs::write(&lock_path, "999999\n").unwrap();

        let guard = acquire_single_instance_lock_at(&lock_path).unwrap();
        drop(guard);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
