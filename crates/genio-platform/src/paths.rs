use std::path::{Path, PathBuf};

const APP_DIR_NAME: &str = "minato-ioe";
const WINDOWS_DIR_NAME: &str = "MinatoIOE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub root: PathBuf,
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub db_file: PathBuf,
    pub state_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub exports_dir: PathBuf,
    pub browser_profile_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub autostart_file: PathBuf,
}

impl AppPaths {
    pub fn default_for_current_platform() -> Self {
        #[cfg(windows)]
        {
            Self::default_windows()
        }
        #[cfg(not(windows))]
        {
            Self::default_linux()
        }
    }

    pub fn default_windows() -> Self {
        let base = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self::from_root(base.join(WINDOWS_DIR_NAME))
    }

    pub fn default_linux() -> Self {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);

        Self::resolve_linux_with_env(
            &home,
            std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
            std::env::var_os("XDG_STATE_HOME").map(PathBuf::from),
            std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
            std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        )
    }

    pub fn resolve_linux_with_env(
        home: &Path,
        xdg_config_home: Option<PathBuf>,
        xdg_data_home: Option<PathBuf>,
        xdg_state_home: Option<PathBuf>,
        xdg_cache_home: Option<PathBuf>,
        xdg_runtime_dir: Option<PathBuf>,
    ) -> Self {
        let config_base =
            valid_absolute_dir(xdg_config_home).unwrap_or_else(|| home.join(".config"));
        let data_base =
            valid_absolute_dir(xdg_data_home).unwrap_or_else(|| home.join(".local/share"));
        let state_base =
            valid_absolute_dir(xdg_state_home).unwrap_or_else(|| home.join(".local/state"));
        let cache_base = valid_absolute_dir(xdg_cache_home).unwrap_or_else(|| home.join(".cache"));

        let config_dir = config_base.join(APP_DIR_NAME);
        let data_dir = data_base.join(APP_DIR_NAME);
        let state_dir = state_base.join(APP_DIR_NAME);
        let cache_dir = cache_base.join(APP_DIR_NAME);
        let runtime_dir = valid_absolute_dir(xdg_runtime_dir)
            .map(|dir| dir.join(APP_DIR_NAME))
            .unwrap_or_else(|| state_dir.join("run"));

        Self {
            root: data_dir.clone(),
            config_file: config_dir.join("config.toml"),
            config_dir,
            db_file: data_dir.join("minato-ioe.db"),
            exports_dir: data_dir.join("exports"),
            browser_profile_dir: data_dir.join("browser-profile"),
            data_dir,
            logs_dir: state_dir.join("logs"),
            state_dir,
            cache_dir,
            runtime_dir,
            autostart_file: config_base.join("autostart").join("minato-ioe.desktop"),
        }
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self {
            config_dir: root.clone(),
            config_file: root.join("config.toml"),
            data_dir: root.clone(),
            db_file: root.join("minato-ioe.db"),
            state_dir: root.clone(),
            logs_dir: root.join("logs"),
            cache_dir: root.join("cache"),
            exports_dir: root.join("exports"),
            browser_profile_dir: root.join("browser-profile"),
            runtime_dir: root.join("run"),
            autostart_file: root.join("autostart").join("minato-ioe.desktop"),
            root,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            &self.root,
            &self.config_dir,
            &self.data_dir,
            &self.state_dir,
            &self.logs_dir,
            &self.cache_dir,
            &self.exports_dir,
            &self.browser_profile_dir,
            &self.runtime_dir,
        ] {
            std::fs::create_dir_all(dir)?;
            let _ = set_private_dir_permissions(dir);
        }
        Ok(())
    }

    pub fn lock_file(&self) -> PathBuf {
        self.runtime_dir.join("minato-ioe.lock")
    }
}

fn valid_absolute_dir(candidate: Option<PathBuf>) -> Option<PathBuf> {
    candidate.filter(|p| !p.as_os_str().is_empty() && p.is_absolute())
}

pub fn set_private_dir_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn set_private_file_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_xdg_paths_when_env_absent() {
        let home = PathBuf::from("/home/tester");
        let paths = AppPaths::resolve_linux_with_env(&home, None, None, None, None, None);

        assert_eq!(
            paths.config_dir,
            PathBuf::from("/home/tester/.config/minato-ioe")
        );
        assert_eq!(
            paths.config_file,
            PathBuf::from("/home/tester/.config/minato-ioe/config.toml")
        );
        assert_eq!(
            paths.data_dir,
            PathBuf::from("/home/tester/.local/share/minato-ioe")
        );
        assert_eq!(
            paths.db_file,
            PathBuf::from("/home/tester/.local/share/minato-ioe/minato-ioe.db")
        );
        assert_eq!(
            paths.browser_profile_dir,
            PathBuf::from("/home/tester/.local/share/minato-ioe/browser-profile")
        );
        assert_eq!(
            paths.logs_dir,
            PathBuf::from("/home/tester/.local/state/minato-ioe/logs")
        );
        assert_eq!(
            paths.cache_dir,
            PathBuf::from("/home/tester/.cache/minato-ioe")
        );
        assert_eq!(
            paths.runtime_dir,
            PathBuf::from("/home/tester/.local/state/minato-ioe/run")
        );
        assert_eq!(
            paths.autostart_file,
            PathBuf::from("/home/tester/.config/autostart/minato-ioe.desktop")
        );
    }

    #[test]
    fn honors_absolute_xdg_vars_and_ignores_relative_values() {
        let root = std::env::temp_dir().join("minato-xdg-test");
        let home = root.join("home");
        let custom_cfg = root.join("cfg");
        let custom_cache = root.join("cache");
        let custom_run = root.join("run");
        let paths = AppPaths::resolve_linux_with_env(
            &home,
            Some(custom_cfg.clone()),
            Some(PathBuf::from("relative/data")),
            Some(PathBuf::from("")),
            Some(custom_cache.clone()),
            Some(custom_run.clone()),
        );

        let expected_cfg = custom_cfg.join("minato-ioe");
        let expected_autostart = custom_cfg.join("autostart").join("minato-ioe.desktop");
        let expected_data = home.join(".local").join("share").join("minato-ioe");
        let expected_state = home.join(".local").join("state").join("minato-ioe");
        let expected_cache = custom_cache.join("minato-ioe");
        let expected_run = custom_run.join("minato-ioe");

        assert_eq!(paths.config_dir, expected_cfg);
        assert_eq!(paths.autostart_file, expected_autostart);
        assert_eq!(paths.data_dir, expected_data);
        assert_eq!(paths.state_dir, expected_state);
        assert_eq!(paths.cache_dir, expected_cache);
        assert_eq!(paths.runtime_dir, expected_run);
    }

    #[test]
    fn ensure_dirs_creates_private_hierarchy() {
        let root = std::env::temp_dir().join(format!("minato_paths_{}", uuid::Uuid::new_v4()));
        let paths = AppPaths::from_root(root.clone());
        paths.ensure_dirs().unwrap();
        assert!(paths.config_dir.is_dir());
        assert!(paths.logs_dir.is_dir());
        assert!(paths.browser_profile_dir.is_dir());
        assert!(paths.runtime_dir.is_dir());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&paths.browser_profile_dir)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o700);
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
