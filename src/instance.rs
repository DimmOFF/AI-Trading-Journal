//! One process per data folder, so two copies cannot write the same journal.

use anyhow::{Context, Result};

use crate::config::Config;

#[cfg(windows)]
pub struct Guard {
    mutex: windows_sys::Win32::Foundation::HANDLE,
    show: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(unix)]
pub struct Guard(#[allow(dead_code)] std::fs::File);

/// The running instance's "bring the window forward" event.
#[cfg(windows)]
pub struct ShowEvent(usize);

#[cfg(not(windows))]
pub struct ShowEvent;

impl ShowEvent {
    /// Blocking wait on its own thread; `cb` runs once per second launch.
    #[cfg(windows)]
    pub fn wait(self, cb: impl Fn() + Send + 'static) {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        std::thread::spawn(move || loop {
            let handle = self.0 as windows_sys::Win32::Foundation::HANDLE;
            if unsafe { WaitForSingleObject(handle, u32::MAX) } != WAIT_OBJECT_0 {
                return;
            }
            cb();
        });
    }

    #[cfg(not(windows))]
    pub fn wait(self, _cb: impl Fn() + Send + 'static) {}
}

impl Guard {
    #[cfg(windows)]
    pub fn show(&self) -> Option<ShowEvent> {
        Some(ShowEvent(self.show as usize))
    }

    #[cfg(not(windows))]
    pub fn show(&self) -> Option<ShowEvent> {
        None
    }
}

#[cfg(windows)]
fn key(cfg: &Config) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cfg.data_dir.hash(&mut hasher);
    hasher.finish()
}

/// Kernel object names in the per-session namespace, one pair per data folder.
#[cfg(windows)]
fn wide(suffix: &str) -> Vec<u16> {
    format!("Local\\TradingJournalX-{suffix}\0").encode_utf16().collect()
}

/// A named mutex on Windows (per data folder), an advisory file lock elsewhere.
#[cfg(windows)]
pub fn acquire(cfg: &Config) -> Result<Option<Guard>> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW};

    cfg.ensure_dirs().context("creating the data folder")?;
    let name = wide(&format!("{:016x}", key(cfg)));
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        anyhow::bail!("CreateMutexW failed: {}", std::io::Error::last_os_error());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        return Ok(None);
    }
    // Created before the window exists, so a second launch is never missed.
    let event = wide(&format!("{:016x}-show", key(cfg)));
    let show = unsafe { CreateEventW(std::ptr::null(), 0, 0, event.as_ptr()) };
    if show.is_null() {
        unsafe { CloseHandle(handle) };
        anyhow::bail!("CreateEventW failed: {}", std::io::Error::last_os_error());
    }
    Ok(Some(Guard { mutex: handle, show }))
}

/// Ask the running instance to show its window; false when nobody listens.
#[cfg(windows)]
pub fn wake_running(cfg: &Config) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

    let event = wide(&format!("{:016x}-show", key(cfg)));
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    let woke = unsafe { SetEvent(handle) } != 0;
    unsafe { CloseHandle(handle) };
    woke
}

#[cfg(not(windows))]
pub fn wake_running(_cfg: &Config) -> bool {
    false
}

#[cfg(windows)]
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.mutex);
            windows_sys::Win32::Foundation::CloseHandle(self.show);
        }
    }
}

#[cfg(unix)]
pub fn acquire(cfg: &Config) -> Result<Option<Guard>> {
    use std::fs::OpenOptions;
    use std::io;

    use fs2::FileExt;

    cfg.ensure_dirs().context("creating the data folder")?;
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(cfg.data_dir.join("app.lock"))
        .context("opening app.lock")?;
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some(Guard(file))),
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => Ok(None),
        // A filesystem without locking must not stop the journal from opening.
        Err(err) => {
            tracing::warn!("could not lock app.lock: {err}");
            Ok(Some(Guard(file)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_cfg() -> Config {
        Config {
            data_dir: std::env::temp_dir().join(format!("tj-lock-{}", uuid::Uuid::new_v4())),
            mt5_dir: None,
            web_dist: PathBuf::new(),
            host: "127.0.0.1".into(),
            port: 0,
            sync_throttle_seconds: 0.0,
        }
    }

    #[test]
    fn a_second_process_cannot_take_the_lock() {
        let cfg = test_cfg();
        let first = acquire(&cfg).unwrap();
        assert!(first.is_some());
        assert!(acquire(&cfg).unwrap().is_none());
        drop(first);
        assert!(acquire(&cfg).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&cfg.data_dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_second_launch_wakes_the_first() {
        let cfg = test_cfg();
        assert!(!wake_running(&cfg), "nothing is running yet");
        let guard = acquire(&cfg).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        guard.show().unwrap().wait(move || {
            let _ = tx.send(());
        });
        assert!(wake_running(&cfg));
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("the first instance is woken");
        drop(guard);
        let _ = std::fs::remove_dir_all(&cfg.data_dir);
    }
}
