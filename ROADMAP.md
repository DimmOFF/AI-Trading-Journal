# ROADMAP

Expansion plan after the Rust port. Estimates: `S` — up to a day, `M` — a few
days, `L` — a week or more. Within each section, ordered by value per cost.

Already present: MT5 sync through the EA (trades, orders, MFE/MAE, stops), 12
analytics breakdowns, behaviour flags with their cost, prop accounts (phases,
static/trailing DD, daily DD, challenge groups), trade journal (tags, ratings,
screenshots, MFE/MAE bar), day notes, calendar, AI reports, MCP with 16 tools,
desktop + `serve` + `mcp` in one exe.

## 1. Data: the main gap (P0)

- [x] **Trade and report export** — CSV (and PDF later). Today the data is locked
      in `journal.db` with no way out. `S`
- [x] **Automatic DB backup** — `VACUUM INTO` on startup + 7-day rotation, plus a
      "save a copy" button in Settings. `S`
- [x] **CSV import from other brokers** — MT4 HTML, cTrader, IBKR, Binance/Bybit.
      Even a simple import with column mapping removes the single-broker
      dependency. `M`
- [x] **Multi-currency** — `primary_currency` totals only accounts in the main
      currency; the rest drop out of the overall P&L. Needs a manual rate or
      conversion. `S–M`
- [x] **Edit manual trades** — they can be created and deleted, but not
      corrected. `S`

## 2. Missing analytics (P1)

- [x] **Weekday × hour heatmap** — the data is already computed (`weekday`, `hour`
      in `GROUPINGS`), there is no visualisation. The cheapest visible feature. `S`
- [x] **R histogram and result distribution**; underwater/drawdown with recovery
      time and longest DD — today only max DD as a number. `S–M`
- [x] **MFE/MAE aggregates** — the bar exists only on the trade card. A summary of
      "how much I leave on the table" per instrument/setup from
      `position_excursions`. `M`
- [x] **Period comparison in the UI** (month over month, setup over setup) —
      `previous_period` is already computed for the coach but not shown. `S`
- [x] **Cost of mistakes over a period** in money and as a trend — the flags
      already compute `cost`, only a summary is missing. `S`
- [ ] **Monte Carlo / risk of ruin, R-multiple over time** — nice, but not
      first. `L`

## 3. Process and discipline

- [x] **Position size calculator** — lots from % risk, stop in points, point
      value. The most requested missing feature. `S`
- [x] **Playbook / checklist** — a setup library with entry rules and a
      pre-trade checklist. Today there are only setup tags. `M`
- [x] **Limits as a stop signal** — `max_trades_per_day` exists in settings but
      only works as an after-the-fact flag. Needs a banner "daily loss / trade
      limit reached". `S`
- [x] **Goals and progress** — weekly target, min R, trade count, habits /
      streak. `M`
- [x] **Sync health alerts** — `ea_seen_at` already exists: warn "EA silent for 3
      hours", "5 trades without notes". `S`

## 4. Prop trading: the unfinished half (P1)

Today there is target/DD/phases, but not the things that most often fail
challenges:

- [x] **Consistency rule** (max share of one day in profit) and minimum trading
      days, measured over the current phase. `M`
- [ ] **More prop rules** — max positions, news and weekend rules; the news rule
      needs a feed. `M`
- [x] **Payouts / profit split and challenge ROI** including the cost of the
      attempt — what was actually earned on the prop. `M`
- [x] **Automatic phase transition** challenge1 → challenge2 → proplive when the
      target is hit (`kind` is set by hand today). `S`
- [x] **Breach simulator** — "if today were −2%, the challenge would fail":
      the daily and drawdown room left after a hypothetical loss. `S`
- [ ] **Attempt history** pass/fail per phase, kept across promotions. `M`

## 5. AI / MCP

- [ ] **MCP tools for accounts/prop rules, screenshots and reading day notes** —
      writing exists, reading does not; reports could be exposed as MCP
      resources. `S–M`
- [ ] **"Ask Claude about this trade" button** — copies a ready prompt with the
      trade id; `save_trade_feedback` exists but there is no entry point in the
      UI. `S`
- [ ] **Diff context "what changed since the last review"** — partly there
      (`previous_report`), can be strengthened. `S`

## 6. UX and desktop

- [ ] **i18n RU/EN** — the interface is English only. `M`
- [ ] **Tray** — closing the window kills the process, the watcher and sync
      stop. A tray icon with "minimize to tray". `M`
- [ ] **Exe auto-update** (version check) — if it is distributed to other
      machines. `M`
- [ ] **Hotkeys / command palette**, quick trade entry. `S`

## 7. Engineering (P0, but invisible)

- [x] **Logs to a file** — today stderr only, and in a GUI build it goes nowhere;
      a crash on someone else's machine leaves nothing. `S`
- [ ] **CI** — `cargo test` + `clippy` + `npm run build` on every push. `S`
- [ ] **Versioned migrations** (`user_version`) instead of idempotent `ALTER`s in
      `migrate` + a backup before migrating. `M`
- [ ] **Frontend tests**; live checks of the macOS/Linux builds. `M`

## What not to do

Your own chart terminal, a backtest engine, a social network/leaderboards, a
cloud with accounts. That is a different product and it would kill support.

## If we pick five things

1. Logs to a file + automatic DB backup (`S`, removes the risk of losing the
   journal).
2. CSV export of trades and the report (`S`, the data stops being a hostage).
3. Weekday×hour heatmap + R histogram (`S`, the data is already computed).
4. Prop: consistency rule + payouts + automatic phases (`M`, directly about the
   prop-trading case).
5. i18n RU + position size calculator (`M`, daily value).
