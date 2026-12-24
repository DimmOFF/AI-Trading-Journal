//! stderr plus a log file in the data folder: the release build has no console,
//! so without a file a crash on another machine leaves nothing behind.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Writes every tracing event to stderr and the log file.
struct Tee(Arc<Mutex<File>>);

struct TeeWriter(Arc<Mutex<File>>);

impl Write for TeeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        let mut file = self.0.lock().map_err(|_| io::Error::other("log lock poisoned"))?;
        file.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let _ = io::stderr().flush();
        self.0.lock().map_err(|_| io::Error::other("log lock poisoned"))?.flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Tee {
    type Writer = TeeWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TeeWriter(self.0.clone())
    }
}

pub fn init(data_dir: &Path) {
    let builder = tracing_subscriber::fmt().with_max_level(tracing::Level::INFO);
    match open_log(data_dir, MAX_LOG_BYTES) {
        Some(file) => {
            let file = Arc::new(Mutex::new(file));
            // No ANSI codes in the file; stderr-only mode keeps them.
            builder.with_ansi(false).with_writer(Tee(file.clone())).init();
            install_panic_hook(file);
        }
        None => builder.with_writer(io::stderr).init(),
    }
}

fn open_log(data_dir: &Path, max_bytes: u64) -> Option<File> {
    let dir = data_dir.join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("trading-journal-x.log");
    if std::fs::metadata(&path).map(|m| m.len() > max_bytes).unwrap_or(false) {
        // Keep one previous log; a failed rename only means it keeps growing.
        let _ = std::fs::rename(&path, dir.join("trading-journal-x.1.log"));
    }
    OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Panics never reach tracing, and in the GUI build they would otherwise vanish.
fn install_panic_hook(file: Arc<Mutex<File>>) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let line = format!("{} panic: {info}\n", chrono::Utc::now().to_rfc3339());
        // A poisoned lock would mean the panic happened inside the logger itself.
        if let Ok(mut file) = file.lock() {
            let _ = file.write_all(line.as_bytes());
        }
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_a_large_log() {
        let dir = std::env::temp_dir().join(format!("tj-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("trading-journal-x.log"), vec![b'x'; 10]).unwrap();

        assert!(open_log(&dir, 5).is_some());
        assert!(logs.join("trading-journal-x.1.log").exists());
        assert_eq!(std::fs::metadata(logs.join("trading-journal-x.log")).unwrap().len(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
