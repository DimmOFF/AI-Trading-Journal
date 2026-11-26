//! Copy the bundled MT5 Expert Advisor into every MetaTrader 5 data folder.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::config::Config;

const SOURCE: &str = include_str!("../mt5/TradeJournalSync.mq5");
const DEST: &str = "MQL5/Experts/TradeJournal/TradeJournalSync.mq5";

pub fn install(cfg: &Config) -> Result<Value, String> {
    let terminals = terminals(cfg);
    if terminals.is_empty() {
        return Err(
            "MetaTrader 5 wasn't found. In MT5 choose File › Open Data Folder, set TJ_MT5_DIR to that folder and retry."
                .to_string(),
        );
    }
    let mut installed = Vec::new();
    for terminal in terminals {
        let file = install_into(&terminal)?;
        installed.push(json!({
            "terminal": terminal.display().to_string(),
            "file": file.display().to_string(),
            "compile": compile(&terminal, &file),
        }));
    }
    Ok(json!({ "installed": installed }))
}

fn install_into(terminal: &Path) -> Result<PathBuf, String> {
    let file = terminal.join(DEST);
    let dir = file.parent().ok_or("bad EA destination")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(&file, SOURCE).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(file)
}

/// MT5 data folders: the configured export folder's terminal plus the ones under `%APPDATA%`.
fn terminals(cfg: &Config) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // <terminal>/Common/Files/TradeJournal → <terminal>
    if let Some(terminal) = cfg.mt5_dir.as_deref().and_then(|dir| dir.ancestors().nth(3)) {
        if terminal.join("MQL5").is_dir() {
            found.push(terminal.to_path_buf());
        }
    }
    found.extend(crate::config::discover_terminal_dirs());
    found.sort();
    found.dedup();
    found
}

/// Compile with the terminal's own MetaEditor so the EA shows up in Navigator.
/// Returns MetaEditor's `Result:` line, or `None` when it could not be run.
#[cfg(windows)]
fn compile(terminal: &Path, source: &Path) -> Option<String> {
    use std::process::Command;

    let (editor, portable) = metaeditor(terminal)?;
    let log = source.with_extension("log");
    let _ = std::fs::remove_file(&log);
    let mut cmd = Command::new(&editor);
    if portable {
        // Proven form for portable installs: a path relative to the data folder.
        cmd.current_dir(terminal)
            .arg("/compile:MQL5\\Experts\\TradeJournal\\TradeJournalSync.mq5")
            .arg("/portable");
    } else {
        cmd.current_dir(editor.parent()?).arg(format!("/compile:{}", source.display()));
    }
    cmd.arg("/log").output().ok()?;
    let bytes = std::fs::read(&log).ok()?;
    let text = utf16(&bytes);
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with("Result:"))
        .map(str::to_string)
}

#[cfg(not(windows))]
fn compile(_terminal: &Path, _source: &Path) -> Option<String> {
    // shortcut: MetaEditor under Wine is not handled, the user compiles in MetaEditor by hand.
    None
}

#[cfg(windows)]
fn metaeditor(terminal: &Path) -> Option<(PathBuf, bool)> {
    let portable = terminal.join("MetaEditor64.exe");
    if portable.is_file() {
        return Some((portable, true));
    }
    // Non-portable data folders record the install path in origin.txt (UTF-16).
    let origin = std::fs::read(terminal.join("origin.txt")).ok()?;
    let install = utf16(&origin);
    let editor = Path::new(install.trim().trim_start_matches('\u{feff}')).join("MetaEditor64.exe");
    editor.is_file().then(|| (editor, false))
}

#[cfg(windows)]
fn utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_the_ea_into_the_terminal_folder() {
        let terminal = std::env::temp_dir().join(format!("tj-ea-{}", std::process::id()));
        std::fs::create_dir_all(terminal.join("MQL5")).unwrap();

        let file = install_into(&terminal).unwrap();
        assert!(file.ends_with("MQL5/Experts/TradeJournal/TradeJournalSync.mq5"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SOURCE);

        std::fs::remove_dir_all(&terminal).ok();
    }
}
