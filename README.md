<div align="center">

<img src="docs/assets/social-preview.png" alt="Trading Journal X: a free, open-source trading journal for MetaTrader 5 with an AI coach" width="100%">

# Trading Journal X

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
spreadsheets you stop updating after a week. **Trading Journal X** is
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
  can read the code. The one network call is the economic calendar (ForexFactory's
  free weekly feed by default, or TradingView's calendar with actual prints),
  cached in the same database.

## Features

- **Automatic MT5 sync.** A read-only Expert Advisor exports the account, deals,
  orders, open positions, MFE/MAE and a slice of price action around every closed
  position into MT5's shared `Common/Files/TradeJournal` folder. A built-in bridge
  can pull the same data over the terminal's local pipe instead, with no EA. Trades
  are rebuilt from deals: partial closes, commissions, swaps, stop changes and
  broker server time (including New York-close DST) are handled.
- **Dashboard.** Balance, equity, open P&L, win rate, profit factor, expectancy,
  average R and max drawdown with previous-period comparisons; balance curve,
  daily P&L, breakdowns by instrument and session, a weekday × hour heatmap,
  macro-window stats for the first and last ten minutes of the hour, an
  R-multiple histogram, an underwater curve with recovery and longest drawdown,
  a cumulative R curve and a Monte Carlo risk-of-ruin simulation at the risk you
  set, MFE/MAE capture per instrument and setup ("what winners leave on the
  table"), and a side-by-side comparison with the previous period, including
  per setup.
  Click a daily bar, a heatmap cell or a breakdown row to open those trades in
  the journal.
- **Calendar.** Every day shaded by result with trade count and win rate, plus
  pre-session plan, post-session review and mood.
- **News page.** The economic calendar with the actual, forecast and previous
  print as columns, filtered by impact and currency, and a plain-English read of
  what the consensus means before a release and what each surprise usually does
  to the currency and the assets that move with it. For each surprise direction
  the affected assets carry a typical up or down arrow, with indices marked as
  regime-dependent. Pick the source in one
  click: ForexFactory (the default, a short weekly list without actuals) or
  TradingView (a month of events with actuals). The
  week view starts at today and loads earlier days on demand, back to Monday.
  Past
  releases are dimmed and a `Now` line splits them from what is still ahead; a
  banner counts down to the nearest event. It builds a daily and weekly risk
  plan, including the avoid-windows from the account's news rule, and copies a
  ready prompt for the AI coach. Desktop alerts fire N minutes before a
  high-impact event while the app runs, including from the tray. Around a
  release (N minutes either side, set separately) the tray icon turns red for
  high impact, yellow for medium and grey for low; hovering it shows the event,
  the actual, forecast and previous print and the time left or elapsed.
- **Remembers your place.** Window size and position, the dashboard period, the
  selected account and the trade chart's timeframe, Position/Details overlays
  and hidden account name persist in `data/config.json` next to the exe. Only one
  copy runs per data folder: launching it again brings the running window
  forward instead of opening a second one.
- **Trade journal.** Filters and sorting, R-multiple, holding time, every MT5
  deal, a price-excursion bar (MFE/MAE), the candles around the trade on four
  timeframes with an optional long/short position overlay (planned R:R and the
  result in R on hover, expandable to the whole workspace; Ctrl+D saves a PNG to
  `<data folder>/snapshots` and shows the path, Ctrl+C copies it), setup, emotion
  and mistake tags, a 1-5 rating, "followed my plan?", notes and screenshots.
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
- **Command palette.** Ctrl/Cmd+K (or the ⌘K button above the menu) jumps to any
  page or opens the manual trade form from anywhere.
- **Runs in the tray.** Closing the desktop window hides it instead of quitting,
  so the watcher and the local server keep running; the tray menu — or launching
  the exe again — brings it back, and the menu also quits for good.
- **Prop-firm accounts.** Initial balance, profit target, max drawdown (static
  or trailing), daily drawdown, challenge phases/groups, archive and cash flows.
  When a challenge hits its target during a sync, it moves on to the next phase
  by itself and the new phase starts from the current balance. The consistency
  rule (the best day's share of the phase profit) and a minimum number of
  trading days are tracked over the current phase too. A profit split and the
  cost of the attempt turn the phase profit into a payout and its ROI, and a
  simulator shows what a hypothetical loss today would do to the daily and
  drawdown limits. A phase that is passed or breaches a drawdown rule is logged
  in the account's attempt history. The number of open positions is checked
  against a limit too. Two rules use the economic calendar: a trade opened within
  a chosen window of a high-impact event in one of the instrument's currencies,
  and a position held across Saturday. The dashboard card and the News page
  list the next week's high-impact events; they are cached locally so a
  finished phase stays checkable after the weekly feed moves on. Accounts typed
  Real or Demo have no prop rules: their settings hide those fields and the
  dashboard shows no prop card for them. Their label field becomes Account
  label, so they can still be named in the sidebar.
- **Account groups.** Clicking a group header in the sidebar (Prop phase, Prop
  live, Real, Demo) scopes the dashboard, trades, calendar and analytics to
  every account of that type. The chevron next to it folds the group. Both the
  selected scope and the folded groups persist in `data/config.json`.
- **AI coach.** Claude Desktop / Claude Code connects through MCP and can read
  the journal, annotate trades, log manual trades, read and write day notes, set
  trading rules and save reviews. It can also read accounts with their prop
  rules and attempts, and look at a trade's chart screenshots. A button on each
  trade copies a ready prompt about it. 19 tools and 5 prompts
  (`weekly_review`, `monthly_review`, `instrument_review`, `trade_review`,
  `log_trades`).

## Screenshots

**Dashboard** — balance, equity, win rate, profit factor, expectancy, average R
and max drawdown with previous-period comparisons, plus the equity curve, daily
P&L, breakdowns by instrument and session, a weekday × hour heatmap of net P&L,
macro-window stats, an R-multiple histogram, an underwater drawdown curve, a
cumulative R curve, a Monte Carlo risk-of-ruin simulation, MFE/MAE capture per instrument and setup,
and a comparison with the previous period. Click a daily bar, a heatmap cell, a
breakdown row or a wins/losses count to open those trades in the journal.

<img src="docs/screenshots/dashboard.png" alt="Dashboard with balance curve, wins and losses, P&L by instrument and by session" width="100%">

**Calendar** — every day shaded by its result, weekly totals, and a journal for
each day's plan, review and mood.

<img src="docs/screenshots/calendar.png" alt="P&L calendar with daily profit and loss, win rate and weekly totals" width="100%">

**Trades** — filter by instrument, side, outcome, session, setup, emotion,
mistake or source; sort any column and jump into a trade. The period picker here
is local to this page: it starts from the dashboard period, and changing it (or
opening a day from a dashboard card) leaves the dashboard period alone.

<img src="docs/screenshots/trades.png" alt="Trades table with filters, R-multiples and net P&L" width="100%">

**Trade detail** - entry and exit, the stop that defines 1R, every MT5 deal, the
MFE/MAE price-excursion bar, the candles around the trade on four timeframes
(it remembers the one you pick) with entry and exit marked, and the journal with
tags, rating, plan check and chart screenshots.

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
    MT5["MetaTrader 5"] -- "TradeJournalSync EA<br/>JSON / CSV files" --> F["Common/Files/<br/>TradeJournal"]
    MT5 -- "local pipe<br/>(bridge)" --> B["mt5-bridge/<br/>same files"]
    F --> J["Journal core<br/>(Rust + SQLite)"]
    B --> J
    J --> UI["Web UI<br/>React SPA<br/>embedded in the exe"]
    J <--> MCP["MCP server"]
    MCP <--> C["Claude Desktop /<br/>Claude Code"]
    You(("You")) --> UI
    You -- "voice or text" --> C
```

1. **The data source** is either the **EA** on any MT5 chart or the built-in
   **bridge**, which speaks the terminal's local pipe (the one the Python
   `MetaTrader5` package uses). Neither places, changes or closes trades: they
   only read history. The EA writes files to MT5's shared
   `Common/Files/TradeJournal/`; the bridge writes the same file formats to
   `<data folder>/mt5-bridge/`.
2. **The journal core** reads those files, rebuilds trades from deals, and
   computes the statistics, behaviour flags and insights. It stores everything in
   a local SQLite file.
3. **The web UI** is a React SPA embedded in the binary and shown in a native
   window (WebView2 on Windows, WebKit elsewhere). **The MCP server** gives Claude
   19 tools to read the journal, add notes, log trades and save reviews.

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
and writes `dist\windows\TradingJournalX.exe`. On macOS/Linux use
`scripts/build-macos.sh` / `scripts/build-linux.sh`; Linux needs the GTK and
`libappindicator3` development packages for the window and the tray.

Linux distribution packages have their own scripts:

| Script | Output | Needs |
|---|---|---|
| `scripts/build-arch.sh` | `dist/arch/trading-journal-x-<version>-1-<arch>.pkg.tar.zst` | Arch Linux with `base-devel`, `rust`, `nodejs`, `npm`, `pkgconf` |
| `scripts/build-flatpak.sh` | `dist/flatpak/TradingJournalX-<version>-<arch>.flatpak` | `flatpak`, `flatpak-builder`, GNOME 51 Platform and SDK, host build deps above |

The Flatpak bundles the tray libraries, grants home access so MT5 under Wine
remains discoverable, and keeps its data under
`~/.var/app/io.github.dimmoff.TradingJournalX/data/trading-journal-x`. Use
`flatpak run --command=TradingJournalX io.github.dimmoff.TradingJournalX mcp`
for the MCP server.

Run it:

```bat
dist\windows\TradingJournalX.exe
```

The same binary serves the UI in a browser and the MCP server:

| Command | Purpose |
|---|---|
| `TradingJournalX.exe` | Desktop window + local server (default) |
| `TradingJournalX.exe serve [--host H] [--port N] [--no-watch]` | Web app in your browser (default `127.0.0.1:8000`) |
| `TradingJournalX.exe sync [--force]` | Import MT5 trades now; `--force` rebuilds everything |
| `TradingJournalX.exe mcp` | MCP server on stdio (Claude launches this) |

`--no-watch` disables the MT5 watcher and the bridge (useful for a quick look at
data).

## Connect MetaTrader 5

**Settings → MetaTrader 5 connection → Data source** picks how the journal reads
the terminal:

| Source | Needs | Notes |
|---|---|---|
| **EA only** (default) | the EA on one chart | the EA runs inside MT5, so it works on Windows, macOS and Linux; keep the chart open |
| **Bridge only** | a running MT5 terminal (Windows) | no EA and no chart; the journal reads the terminal's local pipe every few seconds |
| **Both** | both of the above | for switching over: sources merge by deal ticket and the EA's stop/target values win |

The bridge exports the same account, deals, symbols, open positions, MFE/MAE and
candles as the EA, into `<data folder>/mt5-bridge/`. One gap: the pipe does not
keep the stop that was in force when a trade was closed by hand, so the
stop-move flag can miss those. That is why **Both** exists: run it for a week or
two, compare, then keep whichever you trust. Leaving it on Both is not the end
state, only a safety net while switching.

### Set up the EA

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

The trade chart is a separate export: for each closed position the EA writes one
`candles_<login>_<position>_<tf>.json` per timeframe with `InpCandlesBefore` (60)
bars before the entry and `InpCandlesAfter` (30) after the exit. Four timeframes
are configurable (`InpTf1`-`InpTf4`, M1/M5/M15/H1 by default; repeat a value to
export fewer), and the trade page switches between them, starting on M15 when it
is present. MT5 does not record the timeframe a trade was opened on, so the
export covers several and nothing is guessed. `InpCandleDays` (30) limits how far
back positions are exported; older trades keep whatever the journal already
stored. A missing timeframe (no bars at the broker) simply hides its button.
The bridge has no inputs of its own: it reads the same four timeframes, the
before/after counts and the history depth from **Settings → Bridge charts**.
History depth (30 days by default, `0` = all history) limits which closed
trades get charts and MFE/MAE; deals are always imported in full. **Full
rebuild** re-exports the bridge's charts with those settings.

The expanded chart can export itself: **Ctrl+D** saves a PNG to
`<data folder>/snapshots` and shows the full path, **Ctrl+C** copies the same
PNG to the clipboard. The camera button in the chart header opens both.

The EA export folder is discovered under
`%APPDATA%\MetaQuotes\Terminal\Common\Files\TradeJournal`. On Linux and macOS it
is also found inside Wine prefixes (`WINEPREFIX`, `~/.wine`, `~/.mt5`, home-level
names like `~/.wine_mt5`, Bottles, PlayOnLinux, Steam Proton, Lutris `~/Games`,
CrossOver), preferring the most recently written folder. Set `TJ_MT5_DIR` to
override the search. The bridge writes to `<data folder>/mt5-bridge` and needs
no setup beyond picking it as the source.

## Data

Everything is local:

| Platform | Default data folder |
|---|---|
| Windows | `<folder with the exe>\data` |
| macOS | `~/Library/Application Support/TradingJournalX` |
| Linux | `$XDG_DATA_HOME/trading-journal-x` (usually `~/.local/share/trading-journal-x`) |

`journal.db` (SQLite) and `screenshots/` live there. Back up that folder and
you have backed up the journal. Override the location with `TJ_DATA_DIR`.

The app also keeps its own copies:

- `backups/journal-YYYY-MM-DD.db` — a `VACUUM INTO` copy written on startup
  (one per day, the last seven are kept). **Settings → Data → Back up now**
  writes one immediately.
- `backups/journal-before-vN-YYYY-MM-DD-HHMMSS.db` — written once before the
  journal's schema is upgraded to version `N`.
- `logs/trading-journal-x.log` — stderr output and panics, rotated at 5 MB to
  `trading-journal-x.1.log`. Useful when the windowed build shows nothing.

**Settings → Data → Trades CSV / Report CSV** exports every closed trade (with
journal tags and notes) or a per-instrument report, for Excel or another
journal. `GET /api/export/trades.csv` and `GET /api/export/report.csv` accept
the same filters as the dashboard (`from`, `to`, `account_id` or `account_ids`
for a whole group, `instrument`, …).

**Settings → Data → Import CSV** reads a CSV from another broker. Headers are
matched by common names (`symbol`/`instrument`, `side`/`direction`, entry and
exit price, volume, open/close time, P&L, commission, stop-loss, take-profit),
so renaming columns in Excel is enough. Rows land as manual trades and can be
edited; importing the same file again skips rows already in the journal. A P&L
column is required unless the symbol's tick value lets the app compute it.
Times are read in the display timezone.

**Settings → General → Exchange rates** converts accounts in other currencies
into the main one for the all-accounts total (`EUR=1.08` means 1 EUR = 1.08 USD).
Without a rate those accounts stay out of that total; per-account and per-group
figures keep their own currency. Trade statistics still sum per-trade P&L
without conversion, so filter by account when comparing currencies.

**Settings → General → Interface language** switches the UI between English
(the default) and Russian. Dates and numbers follow the same choice. API errors,
news sources and AI reports stay in English.

**Settings → Sessions** gives every trade's open time a market session. A session
is a label, a start and end hour, and an IANA timezone, so Frankfurt, London and
New York follow their own daylight saving while Asia (Tokyo) never shifts. Hours
are the market's real trading hours and overlap on purpose: the session that
opened last owns the shared hours, so New York takes over from London at 08:00
New York time. The list shows the hours in your display timezone plus a 24-hour
bar — solid for the hours a session owns, hatched for hours a later session has
taken; the gear opens the session's own wall-clock hours and zone. Changes apply
to trades synced from now on; use Full rebuild to reclassify history.

Environment variables: `TJ_DATA_DIR`, `TJ_MT5_DIR`, `TJ_HOST`, `TJ_PORT`,
`TJ_WEB_DIST`, `TJ_SYNC_THROTTLE_SECONDS`.

## AI coaching (MCP)

Open **Settings** and copy the generated command, or add the server manually:

```bash
claude mcp add --scope user trading-journal-x -- "C:\path\to\TradingJournalX.exe" mcp
```

For Claude Desktop, add to `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "trading-journal-x": {
      "command": "C:\\path\\to\\TradingJournalX.exe",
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
npm test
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
