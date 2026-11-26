//! Desktop mode: the same SPA served in-process and shown in a native window.

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::thread;

use anyhow::{Context, Result};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use tokio::sync::watch;
use wry::{WebContext, WebViewBuilder};

use crate::config::Config;

/// 32×32 RGBA of `assets/icon.png`, used for the window and taskbar icon.
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon.rgba");

/// `--color-page` of the web UI: the window and the WebView2 surface start in
/// this colour, so startup shows the app background instead of a white flash.
/// A CSS spinner cannot help: WebView2 paints nothing until the SPA is ready.
const PAGE_BG: (u8, u8, u8, u8) = (13, 13, 13, 255);

/// Start the server on an ephemeral localhost port and open the window at it.
pub fn run(cfg: Config, watch: bool) -> Result<()> {
    let (ready, port) = mpsc::channel();
    thread::spawn(move || serve(cfg, watch, ready));
    let url = format!("http://127.0.0.1:{}/", port.recv().context("desktop server failed")??);
    open_window(&url)
}

fn serve(cfg: Config, watch: bool, ready: Sender<Result<u16>>) {
    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = ready.send(Err(err.into()));
            return;
        }
    };
    runtime.block_on(async move {
        let listener = match tokio::net::TcpListener::bind("127.0.0.1:0").await {
            Ok(listener) => listener,
            Err(err) => {
                let _ = ready.send(Err(err.into()));
                return;
            }
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(err) => {
                let _ = ready.send(Err(err.into()));
                return;
            }
        };
        let _ = ready.send(Ok(port));

        if watch {
            let (stop_tx, stop_rx) = watch::channel(false);
            let cfg = cfg.clone();
            tokio::spawn(async move {
                let _keep_open = stop_tx; // the watcher stops only when the process exits
                crate::ingest::watch_forever(cfg, stop_rx).await;
            });
        }
        if let Err(err) = axum::serve(listener, crate::api::router(cfg)).await {
            eprintln!("desktop server: {err}");
        }
    });
}

fn open_window(url: &str) -> Result<()> {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Trading Journal")
        .with_background_color(PAGE_BG)
        .with_window_icon(tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32).ok())
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .build(&event_loop)?;
    let mut context = WebContext::new(webview_data_dir());
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_background_color(PAGE_BG)
        .build(&window);
    if let Err(err) = &webview {
        // Windows Sandbox and other minimal images ship without the WebView2 runtime.
        tracing::warn!("the embedded browser is unavailable ({err}); using the system browser");
        window.set_title("Trading Journal — open in your browser");
        crate::notice(
            "The embedded WebView2 browser is not available on this system.\n\
             The journal opens in your default browser instead.\n\
             Close this window to quit.",
        );
        if let Err(err) = open_in_browser(url) {
            tracing::error!("could not open the browser: {err:#}");
        }
    }
    // Dropping the webview closes it, so it must outlive the event loop.
    let _webview = webview;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *control_flow = ControlFlow::Exit;
        }
    });
}

#[cfg(windows)]
fn open_in_browser(url: &str) -> Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = format!("{url}\0").encode_utf16().collect();
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if rc as isize <= 32 {
        anyhow::bail!("ShellExecuteW returned {rc:?} for {url}");
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_in_browser(url: &str) -> Result<()> {
    std::process::Command::new("open").arg(url).spawn().context("opening the browser")?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_in_browser(url: &str) -> Result<()> {
    std::process::Command::new("xdg-open").arg(url).spawn().context("opening the browser")?;
    Ok(())
}

/// WebView2 defaults to `<exe>.WebView2` next to the exe, which fails when the exe lives in Program Files.
fn webview_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let dir = PathBuf::from(base).join("TradingJournal").join("webview2");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}
