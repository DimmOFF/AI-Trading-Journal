//! Desktop mode: the same SPA served in-process and shown in a native window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use tokio::sync::watch;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use wry::{WebContext, WebViewBuilder};

use crate::config::Config;
use crate::instance::ShowEvent;
use crate::news;
use crate::prefs;

/// 32×32 RGBA of `assets/icon.png`, used for the window and taskbar icon.
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon.rgba");

/// `--color-page` of the web UI: the window and the WebView2 surface start in
/// this colour, so startup shows the app background instead of a white flash.
/// A CSS spinner cannot help: WebView2 paints nothing until the SPA is ready.
const PAGE_BG: (u8, u8, u8, u8) = (13, 13, 13, 255);

/// Start the server on an ephemeral localhost port and open the window at it.
pub fn run(cfg: Config, watch: bool, show: Option<ShowEvent>) -> Result<()> {
    let (ready, port) = mpsc::channel();
    let window_cfg = cfg.clone();
    thread::spawn(move || serve(cfg, watch, ready));
    let url = format!("http://127.0.0.1:{}/", port.recv().context("desktop server failed")??);
    open_window(&url, &window_cfg, show)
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

enum UserEvent {
    Show,
    Menu(MenuEvent),
    News(Option<news::Badge>),
    /// Ask the page whether the SPA mounted.
    CheckLoad,
    /// Reload when the page is still blank.
    ReloadIfBlank(u8),
}

fn open_window(url: &str, config: &Config, show: Option<ShowEvent>) -> Result<()> {
    let cfg = config.clone();
    let saved = prefs::load(&cfg).window;
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let mut builder = WindowBuilder::new()
        .with_title("Trading Journal X")
        .with_background_color(PAGE_BG)
        .with_window_icon(tao::window::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32).ok())
        .with_inner_size(LogicalSize::new(1440.0, 900.0));
    // Ignore a saved position outside every desktop: a monitor may be gone.
    if let (Some(width), Some(height)) = (saved.width, saved.height) {
        if width >= 640 && height >= 480 {
            builder = builder.with_inner_size(PhysicalSize::new(width, height));
        }
    }
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        if x.abs() < 20_000 && y.abs() < 20_000 {
            builder = builder.with_position(PhysicalPosition::new(x, y));
        }
    }
    let window = builder.build(&event_loop)?;
    if saved.maximized {
        window.set_maximized(true);
    }
    let mut context = WebContext::new(webview_data_dir());
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(url)
        .with_background_color(PAGE_BG)
        .build(&window);
    if let Err(err) = &webview {
        // Windows Sandbox and other minimal images ship without the WebView2 runtime.
        tracing::warn!("the embedded browser is unavailable ({err}); using the system browser");
        window.set_title("Trading Journal X - open in your browser");
        crate::notice(
            "The embedded WebView2 browser is not available on this system.\n\
             The journal opens in your default browser instead.\n\
             Close this window to keep the journal in the tray; quit from the tray menu.",
        );
        if let Err(err) = open_in_browser(url) {
            tracing::error!("could not open the browser: {err:#}");
        }
    }

    let tray_menu = Menu::new();
    let show_item = MenuItem::new("Open Trading Journal X", true, None);
    let quit_item = MenuItem::new("Quit", true, None);
    tray_menu.append_items(&[&show_item, &quit_item])?;

    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    })));
    let proxy = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            let _ = proxy.send_event(UserEvent::Show);
        }
    }));

    // The tray colour and tooltip follow the news, so they stay right while the
    // window is hidden. A fresh connection is kept open: SQLite is cheap here.
    let news_cfg = cfg.clone();
    let proxy = event_loop.create_proxy();
    thread::spawn(move || {
        let mut conn = None;
        loop {
            if conn.is_none() {
                conn = crate::db::open(&news_cfg).ok();
            }
            if let Some(conn) = &conn {
                let badge = news::tray_badge(conn, crate::util::now());
                let _ = proxy.send_event(UserEvent::News(badge));
            }
            thread::sleep(std::time::Duration::from_secs(15));
        }
    });

    // WebView2 occasionally comes up with an unpainted surface or a navigation
    // that never lands: a black window that stays black until the process
    // restarts. Ask the page whether React mounted and reload it if not.
    let loaded = Arc::new(AtomicBool::new(false));
    let proxy = event_loop.create_proxy();
    thread::spawn(move || {
        for attempt in 1..=3 {
            thread::sleep(Duration::from_secs(4));
            let _ = proxy.send_event(UserEvent::CheckLoad);
            thread::sleep(Duration::from_secs(2));
            let _ = proxy.send_event(UserEvent::ReloadIfBlank(attempt));
        }
    });

    // Dropping the webview closes it, so it must outlive the event loop.
    let webview = webview;
    // A second launch of the exe asks for the window instead of a message box.
    if let Some(show) = show {
        let proxy = event_loop.create_proxy();
        show.wait(move || {
            let _ = proxy.send_event(UserEvent::Show);
        });
    }
    let mut tray: Option<TrayIcon> = None;
    let mut badge: Option<news::Badge> = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {
                // The tray is created once the loop runs: macOS needs that for
                // fullscreen apps, and a failure must not hide the only window.
                match build_tray(tray_menu.clone()) {
                    Ok(icon) => {
                        apply_badge(&icon, badge.as_ref());
                        tray = Some(icon);
                    }
                    Err(err) => tracing::warn!("tray icon unavailable: {err:#}"),
                }
                window.request_redraw();
            }
            Event::UserEvent(UserEvent::News(next)) => {
                if let Some(next) = &next {
                    let changed = badge
                        .as_ref()
                        .map_or(true, |old| old.impact != next.impact || old.tooltip != next.tooltip);
                    if changed {
                        tracing::info!("tray badge: {} | {}", next.impact, next.tooltip.replace('\n', " / "));
                    }
                } else if badge.is_some() {
                    tracing::info!("tray badge cleared");
                }
                badge = next;
                if let Some(tray) = &tray {
                    apply_badge(tray, badge.as_ref());
                }
            }
            Event::UserEvent(UserEvent::CheckLoad) => {
                if let Ok(webview) = &webview {
                    let loaded = loaded.clone();
                    let _ = webview.evaluate_script_with_callback(
                        "Boolean(document.getElementById('root')?.childElementCount)",
                        move |json| {
                            if json.trim() == "true" {
                                loaded.store(true, Ordering::Relaxed);
                            }
                        },
                    );
                }
            }
            Event::UserEvent(UserEvent::ReloadIfBlank(attempt)) => {
                if !loaded.load(Ordering::Relaxed) {
                    if let Ok(webview) = &webview {
                        tracing::warn!("web UI did not mount; reloading ({attempt}/3)");
                        let _ = webview.reload();
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                save_geometry(&window, &cfg);
                // With a tray the journal keeps syncing in the background;
                // without one, closing must still quit.
                if tray.is_some() {
                    window.set_visible(false);
                } else {
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(UserEvent::Show) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Menu(event)) => {
                if event.id == show_item.id() {
                    window.set_visible(true);
                    window.set_minimized(false);
                    window.set_focus();
                } else if event.id == quit_item.id() {
                    save_geometry(&window, &cfg);
                    tray.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}

fn save_geometry(window: &Window, cfg: &Config) {
    let maximized = window.is_maximized();
    let minimized = window.is_minimized();
    let size = window.inner_size();
    let position = window.outer_position().ok();
    // While maximized or minimized, keep the last normal geometry, so the
    // window returns to the size and place the user chose.
    if let Err(err) = prefs::update(cfg, |prefs| {
        prefs.window.maximized = maximized;
        if !maximized && !minimized && size.width >= 640 && size.height >= 480 {
            prefs.window.width = Some(size.width);
            prefs.window.height = Some(size.height);
            if let Some(position) = position {
                prefs.window.x = Some(position.x);
                prefs.window.y = Some(position.y);
            }
        }
    }) {
        tracing::warn!("could not save the window geometry: {err:#}");
    }
}

fn build_tray(menu: Menu) -> Result<TrayIcon> {
    Ok(TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Trading Journal X")
        .with_icon(base_icon()?)
        .build()?)
}

fn base_icon() -> std::result::Result<tray_icon::Icon, tray_icon::BadIcon> {
    tray_icon::Icon::from_rgba(ICON_RGBA.to_vec(), 32, 32)
}

/// Recolour the blue body of the logo; the white highlights stay readable on
/// every colour. Transparent pixels stay transparent.
fn tint(rgba: &[u8], color: [u8; 3]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.chunks_exact_mut(4) {
        if px[3] > 0 && !(px[0] > 200 && px[1] > 200 && px[2] > 200) {
            px[..3].copy_from_slice(&color);
        }
    }
    out
}

fn apply_badge(tray: &TrayIcon, badge: Option<&news::Badge>) {
    let (icon, tooltip) = match badge {
        Some(badge) => {
            let color = match badge.impact.as_str() {
                "High" => [220, 38, 38],
                "Medium" => [234, 179, 8],
                _ => [148, 163, 184],
            };
            (
                tray_icon::Icon::from_rgba(tint(ICON_RGBA, color), 32, 32),
                badge.tooltip.clone(),
            )
        }
        None => (base_icon(), "Trading Journal X".to_string()),
    };
    match icon {
        Ok(icon) => {
            if let Err(err) = tray.set_icon(Some(icon)) {
                tracing::warn!("could not set the tray icon: {err}");
            }
        }
        Err(err) => tracing::warn!("could not build the tray icon: {err}"),
    }
    if let Err(err) = tray.set_tooltip(Some(tooltip)) {
        tracing::warn!("could not set the tray tooltip: {err}");
    }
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
    let dir = PathBuf::from(base).join("TradingJournalX").join("webview2");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_keeps_transparency_and_white_highlights() {
        let source = [
            10, 20, 30, 255, // blue body
            255, 255, 255, 255, // white highlight
            10, 20, 30, 0, // transparent
        ];
        let out = tint(&source, [220, 38, 38]);
        assert_eq!(&out[0..4], &[220, 38, 38, 255]);
        assert_eq!(&out[4..8], &[255, 255, 255, 255]);
        assert_eq!(&out[8..12], &[10, 20, 30, 0]);
    }
}
