//! Runtime configuration from `TJ_*` environment variables, plus MT5 folder discovery.

use std::env;
use std::path::{Path, PathBuf};

pub const EXPORT_SUBDIR: &str = "TradeJournal";

#[derive(Clone, Debug)]
pub struct Config {
    pub data_dir: PathBuf,
    pub mt5_dir: Option<PathBuf>,
    pub web_dist: PathBuf,
    pub host: String,
    pub port: u16,
    pub sync_throttle_seconds: f64,
}

fn exe_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_path(key: &str) -> Option<PathBuf> {
    env::var(key).ok().filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn first_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|p| p.is_dir())
        .or_else(|| candidates.first())
        .cloned()
}

/// Per-user data folder on macOS and Linux: writing next to the binary would
/// modify the signed `.app` bundle and fails for system installs.
fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            let base = PathBuf::from(home).join("Library").join("Application Support");
            return move_old_data_dir(base.join("TradingJournal"), base.join("TradingJournalX"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(dir) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            let base = PathBuf::from(dir);
            return move_old_data_dir(base.join("trading-journal"), base.join("trading-journal-x"));
        }
        if let Some(home) = env::var_os("HOME") {
            let base = PathBuf::from(home).join(".local").join("share");
            return move_old_data_dir(base.join("trading-journal"), base.join("trading-journal-x"));
        }
    }
    exe_dir().join("data")
}

/// The app used to be called TradingJournal: move the old per-user folder once.
/// If it cannot be moved, keep using it rather than start with an empty journal.
#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn move_old_data_dir(old: PathBuf, new: PathBuf) -> PathBuf {
    if new.is_dir() || !old.is_dir() {
        return new;
    }
    if std::fs::rename(&old, &new).is_ok() {
        new
    } else {
        old
    }
}

fn web_dist_dir() -> PathBuf {
    if let Some(p) = env_path("TJ_WEB_DIST") {
        return p;
    }
    // Module-relative path keeps `cargo run` working without any setup.
    let candidates = [
        exe_dir().join("web").join("dist"),
        env::current_dir().unwrap_or_default().join("web").join("dist"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("web")
            .join("dist"),
    ];
    first_existing(&candidates).unwrap_or_else(|| candidates[0].clone())
}

impl Config {
    pub fn from_env() -> Self {
        let data_dir = env_path("TJ_DATA_DIR").unwrap_or_else(default_data_dir);
        Self {
            data_dir,
            mt5_dir: env_path("TJ_MT5_DIR"),
            web_dist: web_dist_dir(),
            host: env::var("TJ_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
            port: env::var("TJ_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8000),
            sync_throttle_seconds: env::var("TJ_SYNC_THROTTLE_SECONDS")
                .ok()
                .and_then(|p| p.parse().ok())
                .unwrap_or(30.0),
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("journal.db")
    }

    pub fn screenshots_dir(&self) -> PathBuf {
        self.data_dir.join("screenshots")
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(self.screenshots_dir())
    }
}

/// Folder the EA writes into: `%APPDATA%\MetaQuotes\Terminal\Common\Files\TradeJournal`.
///
/// On Linux and macOS Wine prefixes have no `%APPDATA%`; their export folders are
/// scanned instead, and the most recently written one wins.
pub fn discover_mt5_dir(cfg: &Config) -> Option<PathBuf> {
    if let Some(dir) = &cfg.mt5_dir {
        return Some(dir.clone());
    }
    if let Some(appdata) = env_path("APPDATA") {
        return Some(export_dir(&appdata));
    }
    #[cfg(not(windows))]
    {
        let candidates = wine_export_candidates(&wine_prefixes());
        if let Some(dir) = pick_export_dir(&candidates) {
            return Some(dir);
        }
    }
    None
}

fn terminal_root(appdata: &Path) -> PathBuf {
    appdata.join("MetaQuotes").join("Terminal")
}

fn export_dir(appdata: &Path) -> PathBuf {
    terminal_root(appdata)
        .join("Common")
        .join("Files")
        .join(EXPORT_SUBDIR)
}

/// MT5 data folders (each has `MQL5/`) below a `MetaQuotes/Terminal` folder.
pub fn terminals_under(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("MQL5").is_dir())
        .collect()
}

/// Wine prefixes from `WINEPREFIX`, common prefix locations, and home-level
/// folders that look like a prefix (for example `~/.wine_mt5`).
#[cfg(not(windows))]
fn wine_prefixes() -> Vec<PathBuf> {
    wine_prefixes_from(
        env_path("WINEPREFIX").as_deref(),
        env::var_os("HOME").map(PathBuf::from).as_deref(),
    )
}

#[cfg(any(not(windows), test))]
fn wine_prefixes_from(explicit: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut prefixes = Vec::new();
    if let Some(dir) = explicit {
        prefixes.push(dir.to_path_buf());
    }
    let Some(home) = home else {
        return prefixes;
    };
    prefixes.push(home.join(".wine"));
    prefixes.push(home.join(".mt5"));
    for root in [
        home.join(".local/share/wineprefixes"),
        home.join(".PlayOnLinux/wineprefix"),
        home.join(".local/share/bottles/bottles"),
        home.join(".var/app/com.usebottles.bottles/data/bottles/bottles"),
    ] {
        prefixes.extend(child_dirs(&root));
    }
    for root in [
        home.join(".local/share/Steam/steamapps/compatdata"),
        home.join(".steam/steam/steamapps/compatdata"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/compatdata"),
    ] {
        prefixes.extend(child_dirs(&root).into_iter().map(|p| p.join("pfx")));
    }
    prefixes.extend(
        child_dirs(&home.join("Games"))
            .into_iter()
            .filter(|p| p.join("drive_c").is_dir()),
    );
    if let Ok(entries) = std::fs::read_dir(&home) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let wine_like = name.starts_with(".wine")
                || name.starts_with(".mt5")
                || name.contains("wine")
                || name.contains("metatrader");
            if wine_like && path.join("drive_c").is_dir() {
                prefixes.push(path);
            }
        }
    }
    #[cfg(target_os = "macos")]
    for root in [
        home.join("Library")
            .join("Application Support")
            .join("CrossOver")
            .join("Bottles"),
        home.join("Library")
            .join("Application Support")
            .join("Whisky")
            .join("Bottles"),
    ] {
        prefixes.extend(child_dirs(&root));
    }
    let mut seen = std::collections::HashSet::new();
    prefixes.retain(|path| seen.insert(path.clone()));
    prefixes
}

#[cfg(any(not(windows), test))]
fn child_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// `AppData/Roaming` of every user inside a Wine prefix that has MT5 data.
#[cfg(any(not(windows), test))]
fn wine_roamings(prefix: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(prefix.join("drive_c").join("users")) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path().join("AppData").join("Roaming"))
        .filter(|roaming| roaming.join("MetaQuotes").join("Terminal").is_dir())
        .collect();
    found.sort();
    found
}

#[cfg(any(not(windows), test))]
fn wine_export_candidates(prefixes: &[PathBuf]) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for prefix in prefixes {
        for roaming in wine_roamings(prefix) {
            candidates.push(export_dir(&roaming));
        }
    }
    candidates
}

#[cfg(any(not(windows), test))]
fn pick_export_dir(candidates: &[PathBuf]) -> Option<PathBuf> {
    newest_existing(candidates).or_else(|| candidates.first().cloned())
}

#[cfg(any(not(windows), test))]
fn newest_existing(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .filter(|path| path.is_dir())
        .max_by_key(|path| latest_modified(path))
        .cloned()
}

#[cfg(any(not(windows), test))]
fn latest_modified(dir: &Path) -> std::time::SystemTime {
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.metadata().ok()?.modified().ok())
        .max()
        .unwrap_or(std::time::UNIX_EPOCH)
}

/// MT5 data folders (each has `MQL5/`) where Expert Advisors are installed.
pub fn discover_terminal_dirs() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(appdata) = env_path("APPDATA") {
        found.extend(terminals_under(&terminal_root(&appdata)));
    }
    #[cfg(not(windows))]
    for prefix in wine_prefixes() {
        for roaming in wine_roamings(&prefix) {
            found.extend(terminals_under(&terminal_root(&roaming)));
        }
    }
    found.sort();
    found.dedup();
    found
}

pub fn claude_desktop_config_path() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        return PathBuf::from(appdata).join("Claude").join("claude_desktop_config.json");
    }
    PathBuf::from(".config/Claude/claude_desktop_config.json")
}

#[cfg(test)]
mod tests {
    use super::{
        export_dir, move_old_data_dir, pick_export_dir, terminal_root, terminals_under,
        wine_export_candidates, wine_prefixes_from, wine_roamings,
    };

    fn add_wine_terminal(prefix: &std::path::Path, terminal: &str, with_export: bool) {
        let roaming = prefix
            .join("drive_c")
            .join("users")
            .join("archuser")
            .join("AppData")
            .join("Roaming");
        std::fs::create_dir_all(
            roaming
                .join("MetaQuotes")
                .join("Terminal")
                .join(terminal)
                .join("MQL5"),
        )
        .unwrap();
        if with_export {
            std::fs::create_dir_all(export_dir(&roaming)).unwrap();
        }
    }

    fn fake_wine_prefix(name: &str, terminal: &str, with_export: bool) -> std::path::PathBuf {
        let prefix = std::env::temp_dir().join(format!("tj-{name}-{}", uuid::Uuid::new_v4()));
        add_wine_terminal(&prefix, terminal, with_export);
        prefix
    }

    #[test]
    fn custom_home_wine_prefixes_are_discovered() {
        let home = std::env::temp_dir().join(format!("tj-home-{}", uuid::Uuid::new_v4()));
        let arch = home.join(".wine_mt5");
        add_wine_terminal(&arch, "A", true);
        let lutris = home.join("Games").join("mt5");
        add_wine_terminal(&lutris, "B", true);
        std::fs::create_dir_all(home.join(".cache")).unwrap();

        let prefixes = wine_prefixes_from(None, Some(&home));
        assert!(prefixes.contains(&arch));
        assert!(prefixes.contains(&lutris));
        assert!(!prefixes.contains(&home.join(".cache")));
        let candidates = wine_export_candidates(&prefixes);
        assert_eq!(candidates.len(), 2);
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn wine_prefix_export_folder_and_terminals_are_found() {
        let prefix = fake_wine_prefix("wine", "A1B2", false);
        let roamings = wine_roamings(&prefix);
        assert_eq!(roamings.len(), 1);
        let expected_export = export_dir(&roamings[0]);
        assert!(!expected_export.exists());

        // Before the EA runs the expected path is still reported.
        let candidates = wine_export_candidates(std::slice::from_ref(&prefix));
        assert_eq!(pick_export_dir(&candidates), Some(expected_export.clone()));

        let terminals = terminals_under(&terminal_root(&roamings[0]));
        assert_eq!(terminals.len(), 1);
        assert!(terminals[0].join("MQL5").is_dir());
        std::fs::remove_dir_all(&prefix).ok();
    }

    #[test]
    fn the_most_recently_written_wine_export_folder_wins() {
        let first = fake_wine_prefix("wine-old", "A", true);
        let second = fake_wine_prefix("wine-new", "B", true);
        let old_file = export_dir(&wine_roamings(&first)[0]).join("account_1.json");
        std::fs::write(&old_file, b"{}").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old_file)
            .unwrap()
            .set_modified(
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000),
            )
            .unwrap();
        let new_file = export_dir(&wine_roamings(&second)[0]).join("account_2.json");
        std::fs::write(&new_file, b"{}").unwrap();

        let candidates = wine_export_candidates(&[first.clone(), second.clone()]);
        assert_eq!(
            pick_export_dir(&candidates),
            Some(export_dir(&wine_roamings(&second)[0]))
        );
        std::fs::remove_dir_all(&first).ok();
        std::fs::remove_dir_all(&second).ok();
    }

    #[test]
    fn moves_the_old_data_folder_once() {
        let base = std::env::temp_dir().join(format!("tj-adopt-{}", uuid::Uuid::new_v4()));
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("journal.db"), b"x").unwrap();

        assert_eq!(move_old_data_dir(old.clone(), new.clone()), new);
        assert!(new.join("journal.db").exists());
        assert!(!old.exists());

        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(move_old_data_dir(old, new.clone()), new);
        let _ = std::fs::remove_dir_all(&base);
    }
}
