//! Runtime configuration from `TJ_*` environment variables, plus MT5 folder discovery.

use std::env;
use std::path::PathBuf;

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
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("TradingJournal");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(dir) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir).join("trading-journal");
        }
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("trading-journal");
        }
    }
    exe_dir().join("data")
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
/// shortcut: only the Windows and `TJ_MT5_DIR` locations are discovered; Wine/macOS prefixes are not, add them here if the app must run there.
pub fn discover_mt5_dir(cfg: &Config) -> Option<PathBuf> {
    if let Some(dir) = &cfg.mt5_dir {
        return Some(dir.clone());
    }
    let appdata = env::var("APPDATA").ok()?;
    let candidate = PathBuf::from(appdata)
        .join("MetaQuotes")
        .join("Terminal")
        .join("Common")
        .join("Files")
        .join(EXPORT_SUBDIR);
    Some(candidate)
}

/// MT5 data folders (each has `MQL5/`) where Expert Advisors are installed.
///
/// shortcut: only `%APPDATA%` terminals are scanned; add portable/Wine installs here if needed.
pub fn discover_terminal_dirs() -> Vec<PathBuf> {
    let Ok(appdata) = env::var("APPDATA") else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(PathBuf::from(appdata).join("MetaQuotes").join("Terminal")) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("MQL5").is_dir())
        .collect();
    found.sort();
    found
}

pub fn claude_desktop_config_path() -> PathBuf {
    if let Ok(appdata) = env::var("APPDATA") {
        return PathBuf::from(appdata).join("Claude").join("claude_desktop_config.json");
    }
    PathBuf::from(".config/Claude/claude_desktop_config.json")
}
