use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Chromium,
    Edge,
    Brave,
    Custom,
}

impl BrowserKind {
    pub fn pref_key(&self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Chromium => "chromium",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserCandidate {
    pub kind: BrowserKind,
    pub display_name: String,
    pub executable_path: PathBuf,
}

pub fn discover_installed_browsers() -> Vec<BrowserCandidate> {
    #[cfg(windows)]
    {
        discover_windows_browsers()
    }
    #[cfg(not(windows))]
    {
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        for extra in [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/google/chrome",
            "/opt/microsoft/msedge",
            "/opt/brave.com/brave",
            "/snap/bin",
        ] {
            let p = PathBuf::from(extra);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
        discover_linux_browsers_in_dirs(&dirs)
    }
}

#[cfg(windows)]
fn discover_windows_browsers() -> Vec<BrowserCandidate> {
    let mut found = Vec::new();
    let local_app = std::env::var("LOCALAPPDATA").unwrap_or_default();

    let edge_candidates = [
        PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(&local_app).join(r"Microsoft\Edge\Application\msedge.exe"),
    ];
    for p in edge_candidates {
        if p.is_file() {
            found.push(BrowserCandidate {
                kind: BrowserKind::Edge,
                display_name: "Microsoft Edge".to_string(),
                executable_path: p,
            });
            break;
        }
    }

    let chrome_candidates = [
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(&local_app).join(r"Google\Chrome\Application\chrome.exe"),
    ];
    for p in chrome_candidates {
        if p.is_file() {
            found.push(BrowserCandidate {
                kind: BrowserKind::Chrome,
                display_name: "Google Chrome".to_string(),
                executable_path: p,
            });
            break;
        }
    }

    let brave_candidates = [
        PathBuf::from(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
        PathBuf::from(&local_app).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
    ];
    for p in brave_candidates {
        if p.is_file() {
            found.push(BrowserCandidate {
                kind: BrowserKind::Brave,
                display_name: "Brave Browser".to_string(),
                executable_path: p,
            });
            break;
        }
    }

    found
}

pub fn discover_linux_browsers_in_dirs(search_dirs: &[PathBuf]) -> Vec<BrowserCandidate> {
    const SPECS: &[(&[&str], BrowserKind, &str)] = &[
        (
            &["google-chrome-stable", "google-chrome", "chrome"],
            BrowserKind::Chrome,
            "Google Chrome",
        ),
        (
            &["chromium", "chromium-browser"],
            BrowserKind::Chromium,
            "Chromium",
        ),
        (
            &["microsoft-edge-stable", "microsoft-edge"],
            BrowserKind::Edge,
            "Microsoft Edge",
        ),
        (
            &["brave-browser-stable", "brave-browser"],
            BrowserKind::Brave,
            "Brave Browser",
        ),
    ];

    let mut found = Vec::new();
    let mut seen_canonical: HashSet<PathBuf> = HashSet::new();

    for (names, kind, display_name) in SPECS {
        'spec: for dir in search_dirs {
            for bin_name in *names {
                let candidate = dir.join(bin_name);
                if is_runnable_executable(&candidate) {
                    let key =
                        std::fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
                    if seen_canonical.insert(key) {
                        found.push(BrowserCandidate {
                            kind: *kind,
                            display_name: (*display_name).to_string(),
                            executable_path: candidate,
                        });
                    }
                    break 'spec;
                }
            }
        }
    }

    found
}

/// Validates a user-selected custom browser path.
/// Rejects unsupported non-Chromium browsers (such as Firefox) and non-executable files.
pub fn validate_custom_browser_executable(path: &Path) -> Option<BrowserCandidate> {
    if !is_runnable_executable(path) {
        return None;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.contains("firefox")
        || file_name.contains("librewolf")
        || file_name.contains("zen")
    {
        return None;
    }
    let (kind, display_name) = if file_name.contains("chrome") {
        (BrowserKind::Chrome, "Google Chrome (Custom)")
    } else if file_name.contains("chromium") {
        (BrowserKind::Chromium, "Chromium (Custom)")
    } else if file_name.contains("edge") {
        (BrowserKind::Edge, "Microsoft Edge (Custom)")
    } else if file_name.contains("brave") {
        (BrowserKind::Brave, "Brave Browser (Custom)")
    } else {
        (BrowserKind::Custom, "Chromium-family (Custom)")
    };

    Some(BrowserCandidate {
        kind,
        display_name: display_name.to_string(),
        executable_path: path.to_path_buf(),
    })
}

fn is_runnable_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_mock_executable(path: &Path) {
        std::fs::write(path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn discovers_chromium_family_and_ignores_firefox_and_non_executables() {
        let dir = std::env::temp_dir().join(format!("genio_bdisc_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let chromium = dir.join("chromium");
        let brave = dir.join("brave-browser");
        let firefox = dir.join("firefox");
        let non_exec = dir.join("google-chrome");

        write_mock_executable(&chromium);
        write_mock_executable(&brave);
        write_mock_executable(&firefox);
        std::fs::write(&non_exec, "not executable").unwrap();

        let found = discover_linux_browsers_in_dirs(std::slice::from_ref(&dir));
        assert!(found.iter().any(|b| b.kind == BrowserKind::Chromium));
        assert!(found.iter().any(|b| b.kind == BrowserKind::Brave));
        assert!(!found.iter().any(|b| {
            b.executable_path
                .file_name()
                .and_then(|s| s.to_str())
                == Some("firefox")
        }));

        #[cfg(unix)]
        assert!(!found.iter().any(|b| b.kind == BrowserKind::Chrome));

        assert!(validate_custom_browser_executable(&firefox).is_none());
        assert!(validate_custom_browser_executable(&chromium).is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
