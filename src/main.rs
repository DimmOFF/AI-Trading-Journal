//! `tj` command line: desktop window, web app and MT5 sync.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accounts;
mod analytics;
mod api;
mod behavior;
mod calendar;
mod coaching;
mod config;
mod csv_import;
mod db;
mod desktop;
mod ea;
mod ingest;
mod insights;
mod instruments;
mod journal;
mod logging;
mod mcp;
mod model;
mod position;
mod reports;
mod settings;
mod trades;
mod util;
mod web;

use anyhow::Result;
use clap::{Parser, Subcommand};
use tokio::sync::watch;

use crate::config::Config;

#[derive(Parser)]
#[command(name = "tj", version, about = "AI trading journal: MT5 sync, analytics and web UI")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the journal in a desktop window (default)
    Desktop {
        /// Don't watch the MT5 folder
        #[arg(long = "no-watch")]
        no_watch: bool,
    },
    /// Run the web app (and MT5 watcher)
    Serve {
        #[arg(long)]
        host: Option<String>,
        #[arg(long)]
        port: Option<u16>,
        /// Don't watch the MT5 folder
        #[arg(long = "no-watch")]
        no_watch: bool,
    },
    /// Import new trades from MT5 now
    Sync {
        /// Re-read everything and rebuild all trades
        #[arg(long)]
        force: bool,
    },
    /// Run the MCP server on stdio (for Claude)
    Mcp,
}

fn main() -> Result<()> {
    attach_parent_console();
    // stderr plus `<data>/logs/trading-journal.log`; stdout stays free for `tj mcp`.
    logging::init(&Config::from_env().data_dir);
    tracing::info!("TradingJournal {} starting", env!("CARGO_PKG_VERSION"));

    match run() {
        Ok(()) => Ok(()),
        Err(err) => {
            report_fatal(&err);
            Err(err)
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command.unwrap_or(Command::Desktop { no_watch: false }) {
        Command::Desktop { no_watch } => {
            let cfg = Config::from_env();
            db::init(&cfg)?;
            desktop::run(cfg, !no_watch)?;
        }
        Command::Serve { host, port, no_watch } => {
            let mut cfg = Config::from_env();
            if let Some(host) = host {
                cfg.host = host;
            }
            if let Some(port) = port {
                cfg.port = port;
            }
            db::init(&cfg)?;
            runtime()?.block_on(async move {
                let (stop_tx, stop_rx) = watch::channel(false);
                if !no_watch {
                    tokio::spawn(ingest::watch_forever(cfg.clone(), stop_rx));
                }

                let addr = format!("{}:{}", cfg.host, cfg.port);
                println!("Trading journal on http://{addr}");
                let listener = tokio::net::TcpListener::bind(&addr).await?;
                axum::serve(listener, api::router(cfg))
                    .with_graceful_shutdown(async move {
                        let _ = tokio::signal::ctrl_c().await;
                        let _ = stop_tx.send(true);
                    })
                    .await?;
                Ok::<(), anyhow::Error>(())
            })?;
        }
        Command::Sync { force } => {
            let cfg = Config::from_env();
            db::init(&cfg)?;
            let result = ingest::run_sync(&cfg, force);
            println!("{}", serde_json::to_string_pretty(&result.as_dict())?);
        }
        Command::Mcp => {
            let cfg = Config::from_env();
            mcp::serve(cfg)?;
        }
    }
    Ok(())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread().enable_all().build()?)
}

#[cfg(all(windows, not(debug_assertions)))]
fn attach_parent_console() {
    // Built as a GUI app so no console window flashes; reattach when started from a terminal.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(u32::MAX);
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn attach_parent_console() {}

#[cfg(all(windows, not(debug_assertions)))]
fn report_fatal(err: &anyhow::Error) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    // The release build has no console window, so a startup failure would look like nothing happened.
    let text: Vec<u16> = format!("{err:#}\0").encode_utf16().collect();
    let title: Vec<u16> = "Trading Journal\0".encode_utf16().collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn report_fatal(err: &anyhow::Error) {
    eprintln!("error: {err:#}");
}

/// Blocking notice for the windowless release build; stderr elsewhere.
pub(crate) fn notice(text: &str) {
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};

        let text: Vec<u16> = format!("{text}\0").encode_utf16().collect();
        let title: Vec<u16> = "Trading Journal\0".encode_utf16().collect();
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
    }
    #[cfg(not(all(windows, not(debug_assertions))))]
    eprintln!("{text}");
}
