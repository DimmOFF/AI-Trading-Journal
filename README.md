<div align="center">

<img src="docs/assets/social-preview.png" alt="AI Trading Journal: a free, open-source trading journal for MetaTrader 5 with an AI coach" width="100%">

# AI Trading Journal

**Every MetaTrader 5 trade syncs automatically. Review your P&L calendar, journal your setups and emotions, and get AI coaching from Claude on what's working and what's losing you money.**

Free forever · Open source (MIT) · One native binary · No subscription · No cloud account · Your data stays private

[![License: MIT](https://img.shields.io/badge/license-MIT-3987e5.svg)](LICENSE)
[![MetaTrader 5](https://img.shields.io/badge/MetaTrader-5-0ca30c.svg)](#connect-metatrader-5)
[![AI coach: Claude MCP](https://img.shields.io/badge/AI%20coach-Claude%20MCP-d97757.svg)](#ai-coaching-mcp)
[![Core: Rust](https://img.shields.io/badge/core-Rust-dea584.svg)](https://www.rust-lang.org/)
[![UI: React + Vite](https://img.shields.io/badge/UI-React%20%2B%20Vite-61dafb.svg)](web/)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](ROADMAP.md)

[Features](#features) · [Screenshots](#screenshots) · [How it works](#how-it-works) · [Quick start](#quick-start-from-source) · [AI coaching](#ai-coaching-mcp) · [Roadmap](ROADMAP.md)

</div>

---

<p align="center">
  <img src="docs/assets/demo.gif" alt="Demo: MT5 sync, dashboard, P&L calendar, trade journal and AI coach" width="100%">
  <br>
  <sub>Dashboard, calendar, trade journal and AI coach — recorded on the built-in demo account</sub>
</p>

## Why this trading journal?

Most trading journals are paid web apps that want your broker login, or
spreadsheets you stop updating after a week. **AI Trading Journal** is
different:

- **It fills itself in.** A small, read-only MT5 Expert Advisor exports your full
  history and every new fill. Trades show up seconds after they close: partial
  closes, commissions, swaps, stop-loss changes and MFE/MAE included.
- **It tells you why you're losing.** Built-in analytics flag revenge trading,
  overtrading, widened stops, early exits, sizing up after losses and losing
  sessions, and put a dollar cost on each.
- **It has a real AI coach.** Connect Claude through MCP and ask, in plain
  English, *"What's my worst habit on gold this month?"* Claude reads your
  journal, writes a per-instrument review, and saves it into the app.
- **It's yours.** Everything is stored in a local SQLite file on your machine.
  No account and no upload; the whole backend is one native Rust binary, and you
  can read the code.

## Features

- **Automatic MT5 sync.** A read-only Expert Advisor exports the account, deals,
  orders, open positions and MFE/MAE into MT5's shared `Common/Files/TradeJournal`
  folder. Trades are rebuilt from deals: partial closes, commissions, swaps,
  stop changes and broker server time (including New York-close DST) are handled.
- **Dashboard.** Balance, equity, open P&L, win rate, profit factor, expectancy,
  average R and max drawdown with previous-period comparisons; balance curve,
  daily P&L, breakdowns by instrument and session, a weekday × hour heatmap, an
  R-multiple histogram, an underwater curve with recovery and longest drawdown,
  MFE/MAE capture per instrument and setup ("what winners leave on the table"),
  and a side-by-side comparison with the previous period, including per setup.
- **Calendar.** Every day shaded by result with trade count and win rate, plus
  pre-session plan, post-session review and mood.
- **Trade journal.** Filters and sorting, R-multiple, holding time, every MT5
  deal, a price-excursion bar (MFE/MAE), setup/emotion/mistake tags, a 1–5
  rating, "followed my plan?", notes and chart screenshots.
- **Per-instrument analytics.** A verdict per symbol (edge / leaking /
  breakeven / too few trades), its own equity curve and breakdowns by session,
  weekday, direction, setup, exit type, hold time, emotion and mistake. Broker
  suffixes (`EURUSD.m`, `XAUUSD+`, `#US30`) are merged.
- **Position size calculator.** On an instrument page: balance, risk % and the
  stop in points give the lot size, using the broker's tick value for that
  symbol.
- **Behaviour flags with a dollar cost.** Revenge trading, overtrading, missing
  or late stops, widened stops, losses beyond 1R, holding losers, early exits,
  sizing up after a loss, losing sessions and weekdays. The dashboard totals the
  P&L of flagged trades (counted once) and shows its weekly trend.
- **Playbook.** A setup library: entry rules per setup and a checklist to tick
  before entering a trade.
- **Goals and progress.** A weekly profit target as a share of the balance, a
  trade count and a minimum average R, shown as progress bars on the dashboard
  together with the run of days that have a day note.
- **Sync health.** The dashboard warns when the EA has not reported for three
  hours and when five or more closed trades from the last 30 days have no
  journal entry.
- **Daily stop.** A cap on trades per day and on the day's loss as a share of the
  account balance (0 turns a cap off). The dashboard shows an amber banner when
  the trade cap is reached and a red one when the loss cap is, so the day can
  stop there.
- **Prop-firm accounts.** Initial balance, profit target, max drawdown (static
  or trailing), daily drawdown, challenge phases/groups, archive and cash flows.
  When a challenge hits its target during a sync, it moves on to the next phase
  by itself and the new phase starts from the current balance. The consistency
  rule (the best day's share of the phase profit) and a minimum number of
  trading days are tracked over the current phase too. A profit split and the
  cost of the attempt turn the phase profit into a payout and its ROI, and a
  simulator shows what a hypothetical loss today would do to the daily and
  drawdown limits. A phase that is passed or breaches a drawdown rule is logged
  in the account's attempt history.
- **AI coach.** Claude Desktop / Claude Code connects through MCP and can read
  the journal, annotate trades, log manual trades, write day notes, set trading
  rules and save reviews. 16 tools and 5 prompts (`weekly_review`,
  `monthly_review`, `instrument_review`, `trade_review`, `log_trades`).

## Screenshots

**Dashboard** — balance, equity, win rate, profit factor, expectancy, average R
and max drawdown with previous-period comparisons, plus the equity curve, daily
P&L, breakdowns by instrument and session, a weekday × hour heatmap of net P&L,
an R-multiple histogram, an underwater drawdown curve, MFE/MAE capture per
instrument and setup, and a comparison with the previous period.

<img src="docs/screenshots/dashboard.png" alt="Dashboard with balance curve, wins and losses, P&L by instrument and by session" width="100%">

**Calendar** — every day shaded by its result, weekly totals, and a journal for
each day's plan, review and mood.

<img src="docs/screenshots/calendar.png" alt="P&L calendar with daily profit and loss, win rate and weekly totals" width="100%">

**Trades** — filter by instrument, side, outcome, session, setup, emotion,
mistake or source; sort any column and jump into a trade.

<img src="docs/screenshots/trades.png" alt="Trades table with filters, R-multiples and net P&L" width="100%">

**Trade detail** — entry and exit, the stop that defines 1R, every MT5 deal, the
MFE/MAE price-excursion bar, and the journal with tags, rating, plan check and
chart screenshots.

<img src="docs/screenshots/trade-detail.png" alt="Trade detail with execution, MFE/MAE excursion bar, journal tags and screenshots" width="100%">

**Instruments** — a verdict per symbol (edge, leaking, breakeven or too few
trades), its own equity curve, and plain-English insights.

<img src="docs/screenshots/instruments.png" alt="Per-instrument performance cards with verdicts, win rate and insights" width="100%">

<img src="docs/screenshots/instrument-xauusd.png" alt="XAUUSD instrument page with equity curve, breakdown by session and red flags" width="100%">

**AI coach** — connect Claude over MCP and get weekly, monthly, per-instrument
and per-trade reviews written from your own numbers.

<img src="docs/screenshots/coach.png" alt="AI coach page with MCP prompts for Claude" width="100%">

## How it works

```mermaid
flowchart LR
    MT5["MetaTrader 5<br/>+ TradeJournalSync EA<br/>(read-only)"] -- "JSON / CSV files<br/>every new deal" --> J["Journal core<br/>(Rust + SQLite)"]
    J --> UI["Web UI<br/>React SPA<br/>embedded in the exe"]
    J <--> MCP["MCP server"]
    MCP <--> C["Claude Desktop /<br/>Claude Code"]
    You(("You")) --> UI
    You -- "voice or text" --> C
```

1. **The EA** runs on any MT5 chart. It never places, changes or closes trades.
   It writes your account, deals, symbols, open positions and price excursions to
   MT5's shared `Common/Files/TradeJournal/` folder.
2. **The journal core** watches that folder, rebuilds trades from deals, and
   computes the statistics, behaviour flags and insights. It stores everything in
   a local SQLite file.
3. **The web UI** is a React SPA embedded in the binary and shown in a native
   window (WebView2 on Windows, WebKit elsewhere). **The MCP server** gives Claude
   16 tools to read the journal, add notes, log trades and save reviews.

**Built with:** Rust (axum, rusqlite, wry/tao) and React 19, TypeScript, Vite,
Tailwind 4 and Recharts. No Python and no Node.js at runtime.

## Quick start (from source)

You need:

- [Rust](https://rustup.rs/) stable (MSVC toolchain on Windows);
- [Node.js 20+](https://nodejs.org/) to build the web UI;
- WebView2 on Windows (preinstalled on Windows 10/11).

```bat
scripts\build-windows.cmd
```

That runs `npm ci && npm run build` in `web/`, then `cargo build --release`,
and writes `dist\windows\TradingJournal.exe`. On macOS/Linux use
`scripts/build-macos.sh` / `scripts/build-linux.sh`.

Run it:

```bat
dist\windows\TradingJournal.exe
```

The same binary serves the UI in a browser and the MCP server:

| Command | Purpose |
|---|---|
| `TradingJournal.exe` | Desktop window + local server (default) |
| `TradingJournal.exe serve [--host H] [--port N] [--no-watch]` | Web app in your browser (default `127.0.0.1:8000`) |
| `TradingJournal.exe sync [--force]` | Import MT5 trades now; `--force` rebuilds everything |
| `TradingJournal.exe mcp` | MCP server on stdio (Claude launches this) |

`--no-watch` disables the MT5 folder watcher (useful for a quick look at data).

## Connect MetaTrader 5

1. Open **Settings → Install EA** in the app, or copy
   [`mt5/TradeJournalSync.mq5`](mt5/TradeJournalSync.mq5) into
   `MQL5/Experts/` and compile it in MetaEditor (`F7`).
2. In MT5: **Navigator → Expert Advisors → TradeJournalSync**, drag it onto any
   one chart and click OK. Leave the chart open.

The EA contains no trading code and never places or modifies trades. It only
reads history and writes files. New trades arrive within seconds.

MFE/MAE (the price-excursion bar) is computed from M1 bars for every closed
position and cached in `excursions_<login>.csv`. The EA works through them in
batches (`InpExcursionsPerPass`, 200 per pass) and retries a position a few
times if its bars are still downloading. Set `InpExcursionDays` to a positive
number to limit the window (for example 180); `0` means all history. Positions
whose M1 history is no longer available at the broker keep an empty excursion
bar.

The export folder is discovered under
`%APPDATA%\MetaQuotes\Terminal\Common\Files\TradeJournal`. Set `TJ_MT5_DIR` to
point at a different folder (for example under Wine).

## Data

Everything is local:

| Platform | Default data folder |
|---|---|
| Windows | `<folder with the exe>\data` |
| macOS | `~/Library/Application Support/TradingJournal` |
| Linux | `$XDG_DATA_HOME/trading-journal` (usually `~/.local/share/trading-journal`) |

`journal.db` (SQLite) and `screenshots/` live there. Back up that folder and
you have backed up the journal. Override the location with `TJ_DATA_DIR`.

The app also keeps its own copies:

- `backups/journal-YYYY-MM-DD.db` — a `VACUUM INTO` copy written on startup
  (one per day, the last seven are kept). **Settings → Data → Back up now**
  writes one immediately.
- `logs/trading-journal.log` — stderr output and panics, rotated at 5 MB to
  `trading-journal.1.log`. Useful when the windowed build shows nothing.

**Settings → Data → Trades CSV / Report CSV** exports every closed trade (with
journal tags and notes) or a per-instrument report, for Excel or another
journal. `GET /api/export/trades.csv` and `GET /api/export/report.csv` accept
the same filters as the dashboard (`from`, `to`, `account_id`, `instrument`, …).

**Settings → Data → Import CSV** reads a CSV from another broker. Headers are
matched by common names (`symbol`/`instrument`, `side`/`direction`, entry and
exit price, volume, open/close time, P&L, commission, stop-loss, take-profit),
so renaming columns in Excel is enough. Rows land as manual trades and can be
edited; importing the same file again skips rows already in the journal. A P&L
column is required unless the symbol's tick value lets the app compute it.
Times are read in the display timezone.

**Settings → Preferences → Exchange rates** converts accounts in other currencies
into the main one for the all-accounts total (`EUR=1.08` means 1 EUR = 1.08 USD).
Without a rate those accounts stay out of that total; per-account and per-group
figures keep their own currency. Trade statistics still sum per-trade P&L
without conversion, so filter by account when comparing currencies.

Environment variables: `TJ_DATA_DIR`, `TJ_MT5_DIR`, `TJ_HOST`, `TJ_PORT`,
`TJ_WEB_DIST`, `TJ_SYNC_THROTTLE_SECONDS`.

## AI coaching (MCP)

Open **Settings** and copy the generated command, or add the server manually:

```bash
claude mcp add --scope user trading-journal -- "C:\path\to\TradingJournal.exe" mcp
```

For Claude Desktop, add to `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "trading-journal": {
      "command": "C:\\path\\to\\TradingJournal.exe",
      "args": ["mcp"]
    }
  }
}
```

Then restart Claude and try *"Do my weekly trading review"* or
*"What's my worst habit and what is it costing me?"*. Reviews are saved to the
**Coach** page.

| Prompt | What you get |
|---|---|
| `weekly_review` / `monthly_review` | Every instrument you traded: what works, what leaks money, rules to adopt, and a short action plan. |
| `instrument_review` | A 90-day deep dive on one symbol (for example `XAUUSD`). |
| `trade_review` | A critique of one trade (entry, stop, exit, size), attached to the trade. |
| `log_trades` | A guided session for dictating trades from other brokers. |

## Development

```bash
# UI: install once, then rebuild after changing web/src
cd web
npm ci
npm run build

# Rust
cargo test
cargo run --release            # desktop window
cargo run --release -- serve   # browser at 127.0.0.1:8000
```

For UI work with hot reload, run `cargo run -- serve` and `npm run dev` in
`web/` — Vite proxies `/api` and `/screenshots` to port 8000.

`web/dist` is generated and ignored by git. `cargo build` embeds it at compile
time, so rebuild the UI before building the binary; the build script fails with
a clear message when `web/dist` is missing.

### Versioning

The version lives in `Cargo.toml` and is shown in the sidebar and by
`/api/status`. It follows [Semantic Versioning](https://semver.org/): for an
app the public API is what a user already relies on — the data folder and
database schema, the CLI, the HTTP API and the behaviour of the screens.

| Change | Bump |
| --- | --- |
| Incompatible: old data or settings stop working, a route or command changes meaning | **major** `X.0.0` |
| New feature; existing data and calls keep working | **minor** `x.Y.0` |
| Bug fix or internal change with no new feature | **patch** `x.y.Z` |
| Docs only (`.md`, `docs/`, `LICENSE`): the exe is unchanged | none |

Enable the commit hooks once per clone:

```bat
scripts\install-git-hooks.cmd
```

The commit hooks read the [Conventional Commits](https://www.conventionalcommits.org/)
type from the message. A fix or an internal change gets its patch bumped
automatically. A feature (`feat:`) or a breaking change (`!` after the type, or
a `BREAKING CHANGE:` footer) needs a minor or major version, which no hook can
guess: set it in `Cargo.toml`, and the hooks sync `Cargo.lock` and refuse the
commit when the version does not match the type. Docs-only commits leave the
version alone. Rebuild the exe to see the new number.

## Roadmap

Planned features and priorities are in [ROADMAP.md](ROADMAP.md).

## License

[MIT](LICENSE). Rust port and modifications © 2026 Dmitriy Noda. Based on the
original [AI Trading Journal](https://github.com/gillani-hello/ai-trading-journal)
© Syed Muhammad Ali Hassan Gillani.

This software is for journaling and education only. It is **not financial
advice**, and trading carries a high risk of loss. MetaTrader is a trademark of
MetaQuotes Ltd; Claude is a trademark of Anthropic. This project is not
affiliated with either.
