use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserProtocol {
    ChromiumCdp,
    FirefoxBiDi,
}

impl BrowserProtocol {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ChromiumCdp => "CDP",
            Self::FirefoxBiDi => "WebDriver BiDi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Chromium,
    Edge,
    Brave,
    Vivaldi,
    Opera,
    Firefox,
    LibreWolf,
    Floorp,
    Zen,
    Waterfox,
    Custom,
}

impl BrowserKind {
    pub fn pref_key(&self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Chromium => "chromium",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Vivaldi => "vivaldi",
            Self::Opera => "opera",
            Self::Firefox => "firefox",
            Self::LibreWolf => "librewolf",
            Self::Floorp => "floorp",
            Self::Zen => "zen",
            Self::Waterfox => "waterfox",
            Self::Custom => "custom",
        }
    }

    pub fn protocol(&self) -> BrowserProtocol {
        match self {
            Self::Firefox | Self::LibreWolf | Self::Floorp | Self::Zen | Self::Waterfox => {
                BrowserProtocol::FirefoxBiDi
            }
            Self::Chrome
            | Self::Chromium
            | Self::Edge
            | Self::Brave
            | Self::Vivaldi
            | Self::Opera
            | Self::Custom => BrowserProtocol::ChromiumCdp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserCandidate {
    pub kind: BrowserKind,
    pub protocol: BrowserProtocol,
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
            "/opt/vivaldi",
            "/opt/opera",
            "/opt/firefox",
            "/opt/zen",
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

    let specs: Vec<(Vec<PathBuf>, BrowserKind, &str)> = vec![
        (
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
                PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
                PathBuf::from(&local_app).join(r"Microsoft\Edge\Application\msedge.exe"),
            ],
            BrowserKind::Edge,
            "Microsoft Edge",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
                PathBuf::from(&local_app).join(r"Google\Chrome\Application\chrome.exe"),
            ],
            BrowserKind::Chrome,
            "Google Chrome",
        ),
        (
            vec![
                PathBuf::from(
                    r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
                ),
                PathBuf::from(&local_app)
                    .join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            ],
            BrowserKind::Brave,
            "Brave Browser",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Vivaldi\Application\vivaldi.exe"),
                PathBuf::from(&local_app).join(r"Vivaldi\Application\vivaldi.exe"),
            ],
            BrowserKind::Vivaldi,
            "Vivaldi",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Opera\opera.exe"),
                PathBuf::from(&local_app).join(r"Programs\Opera\opera.exe"),
            ],
            BrowserKind::Opera,
            "Opera",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Mozilla Firefox\firefox.exe"),
                PathBuf::from(&local_app).join(r"Mozilla Firefox\firefox.exe"),
            ],
            BrowserKind::Firefox,
            "Mozilla Firefox",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\LibreWolf\librewolf.exe"),
                PathBuf::from(&local_app).join(r"LibreWolf\librewolf.exe"),
            ],
            BrowserKind::LibreWolf,
            "LibreWolf",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Ablaze Floorp\floorp.exe"),
                PathBuf::from(&local_app).join(r"Ablaze Floorp\floorp.exe"),
            ],
            BrowserKind::Floorp,
            "Floorp",
        ),
        (
            vec![
                PathBuf::from(r"C:\Program Files\Zen Browser\zen.exe"),
                PathBuf::from(&local_app).join(r"Zen Browser\zen.exe"),
            ],
            BrowserKind::Zen,
            "Zen Browser",
        ),
        (
            vec![PathBuf::from(r"C:\Program Files\Waterfox\waterfox.exe")],
            BrowserKind::Waterfox,
            "Waterfox",
        ),
    ];

    for (paths, kind, display_name) in specs {
        if let Some(path) = paths.into_iter().find(|p| p.is_file()) {
            found.push(BrowserCandidate {
                kind,
                protocol: kind.protocol(),
                display_name: display_name.to_string(),
                executable_path: path,
            });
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
            &["chromium", "chromium-browser", "ungoogled-chromium"],
            BrowserKind::Chromium,
            "Chromium",
        ),
        (
            &["microsoft-edge-stable", "microsoft-edge"],
            BrowserKind::Edge,
            "Microsoft Edge",
        ),
        (
            &["brave-browser-stable", "brave-browser", "brave"],
            BrowserKind::Brave,
            "Brave Browser",
        ),
        (
            &["vivaldi-stable", "vivaldi"],
            BrowserKind::Vivaldi,
            "Vivaldi",
        ),
        (&["opera-stable", "opera"], BrowserKind::Opera, "Opera"),
        (
            &["firefox", "firefox-esr", "firefox-bin"],
            BrowserKind::Firefox,
            "Mozilla Firefox",
        ),
        (&["librewolf"], BrowserKind::LibreWolf, "LibreWolf"),
        (&["floorp"], BrowserKind::Floorp, "Floorp"),
        (&["zen-browser", "zen"], BrowserKind::Zen, "Zen Browser"),
        (
            &["waterfox", "waterfox-current"],
            BrowserKind::Waterfox,
            "Waterfox",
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
                            protocol: kind.protocol(),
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

/// Validates a user-selected custom browser executable and classifies its remote protocol
/// (Chromium CDP or Firefox/Gecko WebDriver BiDi).
pub fn validate_custom_browser_executable(path: &Path) -> Option<BrowserCandidate> {
    if !is_runnable_executable(path) {
        return None;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (kind, display_name) = if file_name.contains("firefox") {
        (BrowserKind::Firefox, "Mozilla Firefox (Custom)")
    } else if file_name.contains("librewolf") {
        (BrowserKind::LibreWolf, "LibreWolf (Custom)")
    } else if file_name.contains("floorp") {
        (BrowserKind::Floorp, "Floorp (Custom)")
    } else if file_name.contains("waterfox") {
        (BrowserKind::Waterfox, "Waterfox (Custom)")
    } else if file_name == "zen" || file_name.starts_with("zen-") || file_name.contains("zen.exe") {
        (BrowserKind::Zen, "Zen Browser (Custom)")
    } else if file_name.contains("chrome") {
        (BrowserKind::Chrome, "Google Chrome (Custom)")
    } else if file_name.contains("chromium") || file_name.contains("thorium") {
        (BrowserKind::Chromium, "Chromium (Custom)")
    } else if file_name.contains("edge") {
        (BrowserKind::Edge, "Microsoft Edge (Custom)")
    } else if file_name.contains("brave") {
        (BrowserKind::Brave, "Brave Browser (Custom)")
    } else if file_name.contains("vivaldi") {
        (BrowserKind::Vivaldi, "Vivaldi (Custom)")
    } else if file_name.contains("opera") {
        (BrowserKind::Opera, "Opera (Custom)")
    } else {
        (BrowserKind::Custom, "Chromium-family (Custom)")
    };

    Some(BrowserCandidate {
        kind,
        protocol: kind.protocol(),
        display_name: display_name.to_string(),
        executable_path: path.to_path_buf(),
    })
}

fn is_runnable_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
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
    fn discovers_chromium_and_firefox_families_and_ignores_non_executables() {
        let dir = std::env::temp_dir().join(format!("genio_bdisc_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let chromium = dir.join("chromium");
        let brave = dir.join("brave-browser");
        let vivaldi = dir.join("vivaldi");
        let firefox = dir.join("firefox");
        let librewolf = dir.join("librewolf");
        let non_exec = dir.join("google-chrome");

        write_mock_executable(&chromium);
        write_mock_executable(&brave);
        write_mock_executable(&vivaldi);
        write_mock_executable(&firefox);
        write_mock_executable(&librewolf);
        std::fs::write(&non_exec, "not executable").unwrap();

        let found = discover_linux_browsers_in_dirs(std::slice::from_ref(&dir));
        let has = |k, p| found.iter().any(|b| b.kind == k && b.protocol == p);
        assert!(has(BrowserKind::Chromium, BrowserProtocol::ChromiumCdp));
        assert!(has(BrowserKind::Brave, BrowserProtocol::ChromiumCdp));
        assert!(has(BrowserKind::Vivaldi, BrowserProtocol::ChromiumCdp));
        assert!(has(BrowserKind::Firefox, BrowserProtocol::FirefoxBiDi));
        assert!(has(BrowserKind::LibreWolf, BrowserProtocol::FirefoxBiDi));

        #[cfg(unix)]
        assert!(!found.iter().any(|b| b.kind == BrowserKind::Chrome));

        let custom_ff = validate_custom_browser_executable(&firefox).expect("firefox valid");
        assert_eq!(custom_ff.kind, BrowserKind::Firefox);
        assert_eq!(custom_ff.protocol, BrowserProtocol::FirefoxBiDi);

        let custom_chr = validate_custom_browser_executable(&chromium).expect("chromium valid");
        assert_eq!(custom_chr.kind, BrowserKind::Chromium);
        assert_eq!(custom_chr.protocol, BrowserProtocol::ChromiumCdp);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
