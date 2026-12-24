//! Per-installation UI state in `<data>/config.json`: window geometry and the
//! dashboard period and account the user last chose.

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Config;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub window: Window,
    pub period: Option<Value>,
    pub account_id: Option<i64>,
    /// Sidebar group scope (`prop_phase`, `real`, …) when a whole type is selected.
    pub account_group: Option<String>,
    /// Sidebar groups the user collapsed, by group key.
    pub collapsed_groups: Vec<String>,
    /// Trade chart: the timeframe and overlays. `None` until the page stores a choice.
    pub chart_tf: Option<String>,
    pub chart_position: Option<bool>,
    pub chart_details: Option<bool>,
    pub chart_private: Option<bool>,
    pub chart_planned_tp: Option<bool>,
    /// UI language (`en`, `ru`); `None` follows the OS.
    pub language: Option<String>,
    /// Monte Carlo risk per trade, in percent.
    pub montecarlo_risk: Option<f64>,
    /// News filters: the window, impacts and currencies last chosen.
    pub news_range: Option<String>,
    pub news_impacts: Option<Vec<String>>,
    /// The single-currency filter before multi-select; read once when upgrading.
    pub news_currency: Option<String>,
    pub news_currencies: Option<Vec<String>>,
}

/// Physical pixels, so the geometry survives a DPI change. `maximized` wins over
/// the saved size and position at startup.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub maximized: bool,
}

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|err| err.into_inner())
}

fn path(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("config.json")
}

pub fn load(cfg: &Config) -> Prefs {
    let _guard = lock();
    load_unlocked(cfg)
}

fn load_unlocked(cfg: &Config) -> Prefs {
    let Ok(raw) = fs::read_to_string(path(cfg)) else {
        return Prefs::default();
    };
    serde_json::from_str(&raw).unwrap_or_else(|err| {
        tracing::warn!("config.json is malformed, using defaults: {err}");
        Prefs::default()
    })
}

/// Read, change and write the whole file under one lock, so the window thread
/// and the API cannot overwrite each other's fields.
pub fn update(cfg: &Config, change: impl FnOnce(&mut Prefs)) -> Result<Prefs> {
    let _guard = lock();
    let mut prefs = load_unlocked(cfg);
    change(&mut prefs);
    write_unlocked(cfg, &prefs)?;
    Ok(prefs)
}

fn write_unlocked(cfg: &Config, prefs: &Prefs) -> Result<()> {
    cfg.ensure_dirs().context("creating the data folder")?;
    let path = path(cfg);
    let tmp = path.with_extension("json.tmp");
    let mut file = File::create(&tmp).with_context(|| format!("writing {}", tmp.display()))?;
    serde_json::to_writer_pretty(&mut file, prefs)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        let dir = std::env::temp_dir().join(format!("tj-prefs-{}", uuid::Uuid::new_v4()));
        Config {
            data_dir: dir,
            mt5_dir: None,
            web_dist: PathBuf::new(),
            host: "127.0.0.1".into(),
            port: 0,
            sync_throttle_seconds: 0.0,
        }
    }

    #[test]
    fn fields_survive_a_roundtrip_and_are_merged() {
        let cfg = cfg();
        update(&cfg, |p| {
            p.window.x = Some(120);
            p.window.y = Some(80);
            p.window.width = Some(1280);
            p.window.height = Some(720);
            p.period = Some(serde_json::json!({ "kind": "preset", "value": "quarter" }));
        })
        .unwrap();
        let next = update(&cfg, |p| {
            p.account_id = Some(7);
            p.montecarlo_risk = Some(2.5);
            p.news_impacts = Some(vec!["High".into(), "Medium".into()]);
            p.news_currencies = Some(vec!["USD".into(), "EUR".into()]);
        })
        .unwrap();
        assert_eq!(next.account_id, Some(7));
        assert_eq!(next.montecarlo_risk, Some(2.5));
        assert_eq!(next.news_impacts.unwrap(), ["High", "Medium"]);
        assert_eq!(next.news_currencies.unwrap(), ["USD", "EUR"]);
        assert_eq!(next.window.width, Some(1280));
        assert_eq!(next.period.unwrap()["value"], "quarter");
        let loaded = load(&cfg);
        assert_eq!(loaded.window.height, Some(720));
        assert_eq!(loaded.account_id, Some(7));
        assert_eq!(loaded.news_impacts.unwrap(), ["High", "Medium"]);
        assert_eq!(loaded.news_currencies.unwrap(), ["USD", "EUR"]);
        let _ = fs::remove_dir_all(cfg.data_dir);
    }

    #[test]
    fn a_malformed_file_falls_back_to_defaults() {
        let cfg = cfg();
        cfg.ensure_dirs().unwrap();
        fs::write(path(&cfg), "{not json").unwrap();
        assert!(load(&cfg).period.is_none());
        let _ = fs::remove_dir_all(cfg.data_dir);
    }
}
