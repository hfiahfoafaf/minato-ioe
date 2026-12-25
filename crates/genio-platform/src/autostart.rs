use std::path::Path;

use crate::PlatformError;
use crate::paths::{AppPaths, set_private_file_permissions};

const DESKTOP_AUTOSTART_ENTRY: &str = "\
[Desktop Entry]
Type=Application
Version=1.0
Name=Minato IOE
Comment=Native study assistant and IOE exam companion
Exec=minato-ioe
Icon=minato-ioe
Terminal=false
Categories=Utility;Education;
X-GNOME-Autostart-enabled=true
";

pub fn is_autostart_enabled(paths: &AppPaths) -> bool {
    #[cfg(target_os = "linux")]
    {
        paths.autostart_file.is_file()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = paths;
        false
    }
}

pub fn set_autostart(paths: &AppPaths, enabled: bool) -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        set_linux_autostart_file(&paths.autostart_file, enabled)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (paths, enabled);
        Ok(())
    }
}

pub fn set_linux_autostart_file(path: &Path, enabled: bool) -> Result<(), PlatformError> {
    if enabled {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, DESKTOP_AUTOSTART_ENTRY)?;
        let _ = set_private_file_permissions(path);
    } else if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_removes_xdg_autostart_entry() {
        let root = std::env::temp_dir().join(format!("genio_auto_{}", uuid::Uuid::new_v4()));
        let entry = root.join("autostart").join("minato-ioe.desktop");

        set_linux_autostart_file(&entry, true).unwrap();
        assert!(entry.is_file());
        let content = std::fs::read_to_string(&entry).unwrap();
        assert!(content.contains("Exec=minato-ioe"));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));

        set_linux_autostart_file(&entry, false).unwrap();
        assert!(!entry.exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
