use crate::wake::Wake;
use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub window: WindowConfig,
    pub terminal: TerminalConfig,
    pub theme: ThemeConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowConfig {
    pub title: String,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalConfig {
    pub font_size: f32,
    pub scrollback: usize,
    pub shell: Option<String>,
    pub working_directory: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeConfig {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window: WindowConfig {
                title: "Lumi-Term".to_string(),
                width: 1280.0,
                height: 760.0,
            },
            terminal: TerminalConfig {
                font_size: 16.0,
                scrollback: 10_000,
                shell: None,
                working_directory: Some(PathBuf::from("/")),
            },
            theme: ThemeConfig {
                background: [17, 17, 17],
                foreground: [233, 233, 233],
            },
        }
    }
}

impl AppConfig {
    pub fn load_or_create() -> Result<Self> {
        Self::load_or_create_at(&Self::path()?)
    }

    pub fn load_or_create_at(config_path: &Path) -> Result<Self> {
        if config_path.exists() {
            let raw = fs::read_to_string(config_path)
                .with_context(|| format!("reading {}", config_path.display()))?;
            let config = toml::from_str::<Self>(&raw)
                .with_context(|| format!("parsing {}", config_path.display()))?;
            Ok(config)
        } else {
            let config = Self::default();
            config.write_to_disk_at(config_path)?;
            Ok(config)
        }
    }

    pub fn write_to_disk_at(&self, config_path: &Path) -> Result<()> {
        let parent = config_path
            .parent()
            .context("unable to determine config directory")?;
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        let serialized =
            toml::to_string_pretty(self).context("serializing Lumi-Term config to TOML")?;
        fs::write(config_path, serialized)
            .with_context(|| format!("writing {}", config_path.display()))?;
        Ok(())
    }

    pub fn path() -> Result<PathBuf> {
        let project_dirs = ProjectDirs::from("com", "lumi", "lumi-term")
            .context("unable to derive config path from platform")?;
        Ok(project_dirs.config_dir().join("lumi-term.toml"))
    }
}

/// How often the config watcher checks the file's mtime.
pub const CONFIG_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Outcome of checking the config file for a hot-reload.
pub enum ConfigReload {
    /// File unchanged since the last poll; nothing to do.
    Unchanged,
    /// File changed and parsed cleanly; carry the fresh config and its mtime.
    Reloaded(AppConfig, Option<SystemTime>),
    /// File changed but does not parse; keep the last good config. The mtime
    /// is still recorded so we don't re-parse the same broken file every 2s.
    Invalid(Option<SystemTime>),
}

pub fn current_config_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
}

pub fn poll_config_change(path: &Path, last_mtime: Option<SystemTime>) -> ConfigReload {
    let mtime = current_config_mtime(path);
    if mtime == last_mtime {
        return ConfigReload::Unchanged;
    }
    // Startup creates a default config when none exists, but a *deleted*
    // config mid-session must not: load_or_create_at would silently write
    // factory defaults over nothing, discarding the user's settings. Keep
    // the last good values instead.
    if !path.exists() {
        return ConfigReload::Invalid(mtime);
    }
    match AppConfig::load_or_create_at(path) {
        Ok(fresh) => ConfigReload::Reloaded(fresh, mtime),
        Err(_) => ConfigReload::Invalid(mtime),
    }
}

/// A change the watcher reports to the UI.
pub enum ConfigUpdate {
    Reloaded(AppConfig),
    Invalid,
}

/// Watches the config file on a worker thread and wakes the UI only when the
/// file changed, so the UI thread keeps no timer for hot-reloads.
pub struct ConfigWatcher {
    updates: Receiver<ConfigUpdate>,
    stop: Option<Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl ConfigWatcher {
    pub fn start(path: PathBuf, initial_mtime: Option<SystemTime>, wake: Wake) -> Self {
        Self::start_with_interval(path, initial_mtime, wake, CONFIG_POLL_INTERVAL)
    }

    fn start_with_interval(
        path: PathBuf,
        initial_mtime: Option<SystemTime>,
        wake: Wake,
        interval: Duration,
    ) -> Self {
        let (update_tx, updates) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("lumi-term-config-watch".to_owned())
            .spawn(move || watch_config(path, initial_mtime, update_tx, stop_rx, wake, interval))
            .ok();
        Self {
            updates,
            stop: Some(stop_tx),
            worker,
        }
    }

    /// The newest change since the last call. Never blocks.
    pub fn poll(&self) -> Option<ConfigUpdate> {
        let mut latest = None;
        while let Ok(update) = self.updates.try_recv() {
            latest = Some(update);
        }
        latest
    }
}

impl Drop for ConfigWatcher {
    fn drop(&mut self) {
        // Dropping the sender wakes the worker out of recv_timeout so it exits
        // now instead of after another interval.
        self.stop = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn watch_config(
    path: PathBuf,
    mut last_mtime: Option<SystemTime>,
    updates: Sender<ConfigUpdate>,
    stop: Receiver<()>,
    wake: Wake,
    interval: Duration,
) {
    loop {
        match stop.recv_timeout(interval) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        match poll_config_change(&path, last_mtime) {
            ConfigReload::Unchanged => {}
            ConfigReload::Reloaded(config, mtime) => {
                last_mtime = mtime;
                if updates.send(ConfigUpdate::Reloaded(config)).is_err() {
                    return;
                }
                wake();
            }
            ConfigReload::Invalid(mtime) => {
                last_mtime = mtime;
                if updates.send(ConfigUpdate::Invalid).is_err() {
                    return;
                }
                wake();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppConfig, ConfigReload, ConfigUpdate, ConfigWatcher, current_config_mtime,
        poll_config_change,
    };
    use crate::wake::Wake;
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    #[test]
    fn creates_default_config_when_missing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");

        let config = AppConfig::load_or_create_at(&path).expect("load or create");
        assert!(!path.exists() || path.exists());
        assert_eq!(config.window.title, "Lumi-Term");
        assert_eq!(config.terminal.scrollback, 10_000);
        assert_eq!(config.theme.background, [17, 17, 17]);
        assert!(path.exists(), "default config should be written to disk");
    }

    #[test]
    fn roundtrips_through_toml() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");

        let mut config = AppConfig::default();
        config.window.width = 1920.0;
        config.terminal.font_size = 14.5;
        config.terminal.shell = Some("/bin/zsh".to_string());
        config.theme.background = [10, 20, 30];
        config.write_to_disk_at(&path).expect("write");

        let loaded = AppConfig::load_or_create_at(&path).expect("load");
        assert_eq!(loaded.window.width, 1920.0);
        assert_eq!(loaded.terminal.font_size, 14.5);
        assert_eq!(loaded.terminal.shell.as_deref(), Some("/bin/zsh"));
        assert_eq!(loaded.theme.background, [10, 20, 30]);
    }

    #[test]
    fn rejects_invalid_toml() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(&path, "window = { title = 42").expect("write corrupt config");

        let error = AppConfig::load_or_create_at(&path).expect_err("corrupt config must fail");
        assert!(
            error.to_string().contains("parsing"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_config_missing_required_fields() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(&path, "window = { title = \"T\" }").expect("write partial config");

        let error =
            AppConfig::load_or_create_at(&path).expect_err("config missing fields must fail");
        assert!(
            error.to_string().contains("parsing"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_config_with_wrong_field_types() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            r#"
window = { title = 42, width = 100.0, height = 50.0 }
terminal = { font_size = 12.0, scrollback = 500 }
theme = { background = [1, 2, 3], foreground = [4, 5, 6] }
"#,
        )
        .expect("write type-mismatched config");

        let error =
            AppConfig::load_or_create_at(&path).expect_err("type-mismatched config must fail");
        assert!(
            error.to_string().contains("parsing"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn ignores_unknown_fields() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            r#"
window = { title = "T", width = 100.0, height = 50.0, extra_window_key = 1 }
terminal = { font_size = 12.0, scrollback = 500, shell = "/bin/sh", working_directory = "/tmp", extra_terminal_key = true }
theme = { background = [1, 2, 3], foreground = [4, 5, 6], extra_theme_key = "x" }
"#,
        )
        .expect("write config with unknown fields");

        let config = AppConfig::load_or_create_at(&path).expect("load config");
        assert_eq!(config.window.title, "T");
        assert_eq!(config.terminal.scrollback, 500);
        assert_eq!(config.terminal.shell.as_deref(), Some("/bin/sh"));
        assert_eq!(
            config.terminal.working_directory.as_deref(),
            Some(std::path::Path::new("/tmp"))
        );
        assert_eq!(config.theme.background, [1, 2, 3]);
    }

    #[test]
    fn write_to_disk_creates_missing_parent_directories() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir
            .path()
            .join("nested")
            .join("deeper")
            .join("lumi-term.toml");

        AppConfig::default()
            .write_to_disk_at(&path)
            .expect("write to nested path");
        assert!(
            path.exists(),
            "config should be written into a freshly created directory tree"
        );
    }

    #[test]
    fn config_path_targets_lumi_term_toml() {
        let path = AppConfig::path().expect("config path");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("lumi-term.toml")
        );
    }

    // ---- hot reload ----

    #[test]
    fn config_reload_unchanged_when_mtime_matches() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("serialize"),
        )
        .expect("write config");

        let mtime = current_config_mtime(&path);
        assert!(mtime.is_some(), "written file should have an mtime");

        match poll_config_change(&path, mtime) {
            ConfigReload::Unchanged => {}
            _ => panic!("identical mtime must be treated as Unchanged"),
        }
    }

    #[test]
    fn config_reload_reloads_valid_changes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            r#"
window = { title = "First", width = 100.0, height = 50.0 }
terminal = { font_size = 12.0, scrollback = 500 }
theme = { background = [1, 2, 3], foreground = [4, 5, 6] }
"#,
        )
        .expect("write config");
        let old_mtime = current_config_mtime(&path);

        // Give the filesystem a new mtime for the edit.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            &path,
            r#"
window = { title = "Second", width = 200.0, height = 80.0 }
terminal = { font_size = 14.0, scrollback = 2_000 }
theme = { background = [9, 9, 9], foreground = [240, 240, 240] }
"#,
        )
        .expect("rewrite config");

        match poll_config_change(&path, old_mtime) {
            ConfigReload::Reloaded(config, _) => {
                assert_eq!(config.window.title, "Second");
                assert_eq!(config.terminal.scrollback, 2_000);
            }
            _ => panic!("a valid edited config must reload"),
        }
    }

    #[test]
    fn config_reload_reports_invalid_edit_without_crashing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("serialize"),
        )
        .expect("write good config first");
        let good_mtime = current_config_mtime(&path);

        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&path, "terminal = { scrollback = }").expect("write broken config");

        // A mid-edit broken file must surface as Invalid (keep last good
        // config), never as a crash or a silent Unchanged.
        match poll_config_change(&path, good_mtime) {
            ConfigReload::Invalid(_) => {}
            ConfigReload::Reloaded(_, _) => panic!("broken config must not parse"),
            ConfigReload::Unchanged => panic!("changed file must not be reported unchanged"),
        }

        // And the same broken file on the next poll is correctly skipped.
        let bad_mtime = current_config_mtime(&path);
        assert!(matches!(
            poll_config_change(&path, bad_mtime),
            ConfigReload::Unchanged
        ));
    }

    #[test]
    fn config_reload_treats_missing_file_as_invalid_not_fatal() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("deleted-mid-session.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("s"),
        )
        .expect("write config");
        let mtime = current_config_mtime(&path);
        std::fs::remove_file(&path).expect("delete config");

        match poll_config_change(&path, mtime) {
            ConfigReload::Invalid(None) => {}
            _ => panic!("a deleted config must keep the last good values"),
        }
    }

    #[test]
    fn watcher_reports_a_valid_edit_and_wakes_the_ui() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("serialize"),
        )
        .expect("write config");
        let mtime = current_config_mtime(&path);
        let (wake_tx, wake_rx) = mpsc::channel();
        let wake: Wake = Arc::new(move || {
            let _ = wake_tx.send(());
        });
        let watcher = ConfigWatcher::start_with_interval(
            path.clone(),
            mtime,
            wake,
            Duration::from_millis(20),
        );

        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(
            &path,
            r#"
window = { title = "Watched", width = 100.0, height = 50.0 }
terminal = { font_size = 12.0, scrollback = 500 }
theme = { background = [1, 2, 3], foreground = [4, 5, 6] }
"#,
        )
        .expect("rewrite config");

        wake_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("an edit should wake the UI");
        match watcher.poll() {
            Some(ConfigUpdate::Reloaded(config)) => assert_eq!(config.window.title, "Watched"),
            _ => panic!("expected a reloaded config"),
        }
    }

    #[test]
    fn watcher_reports_an_invalid_edit() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("serialize"),
        )
        .expect("write config");
        let mtime = current_config_mtime(&path);
        let (wake_tx, wake_rx) = mpsc::channel();
        let wake: Wake = Arc::new(move || {
            let _ = wake_tx.send(());
        });
        let watcher = ConfigWatcher::start_with_interval(
            path.clone(),
            mtime,
            wake,
            Duration::from_millis(20),
        );

        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, "terminal = { scrollback = }").expect("write broken config");

        wake_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("a broken edit should wake the UI");
        assert!(matches!(watcher.poll(), Some(ConfigUpdate::Invalid)));
    }

    #[test]
    fn watcher_stops_when_dropped() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("lumi-term.toml");
        std::fs::write(
            &path,
            toml::to_string_pretty(&AppConfig::default()).expect("serialize"),
        )
        .expect("write config");
        let mtime = current_config_mtime(&path);
        let wake: Wake = Arc::new(|| {});
        let watcher =
            ConfigWatcher::start_with_interval(path, mtime, wake, Duration::from_secs(60));

        let started = Instant::now();
        drop(watcher);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "dropping the watcher should stop its worker promptly"
        );
    }
}
