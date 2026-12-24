# ROADMAP

Expansion plan after the Rust port. Estimates: `S` — up to a day, `M` — a few
days, `L` — a week or more. Within each section, ordered by value per cost.

Already present: MT5 sync through the EA or the built-in bridge (trades, orders,
MFE/MAE, stops, the candles around each trade on the four timeframes picked in
Settings, 60 bars before the entry and 30 after the exit), 12 analytics
breakdowns, behaviour flags with their cost, prop accounts (phases,
static/trailing DD, daily DD, challenge groups), trade journal (tags, ratings,
screenshots, MFE/MAE bar, trade chart with a position overlay and a PNG
snapshot), day notes, calendar, AI reports, MCP with 19 tools, desktop + `serve`
+ `mcp` in one exe, and one instance per data folder that brings its window
forward when launched again.

## 1. Data (P0)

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
- [x] **Monte Carlo / risk of ruin, R-multiple over time** — nice, but not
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
- [x] **News page and desktop alerts** — the calendar as its own page: day and
      week views, impact and currency filters, actual, forecast and previous
      prints as columns, plain-English scenarios per release, the assets that
      move with it, a daily and weekly risk plan with the account's
      avoid-windows, and OS alerts N minutes before a high-impact event while the
      app runs. Past releases are dimmed, a `Now` line splits them from what is
      ahead and a banner counts down to the nearest event. Around a release the
      tray icon turns red, yellow or grey by impact and its tooltip shows the
      event, the prints and the time left or elapsed. The source is a setting:
      ForexFactory's short weekly list (the default, no actuals) or TradingView's
      month of events with actuals. The week view starts at today and loads
      earlier days on demand, back to Monday. `M`
- [x] **Remember the workspace** — window size and position, the dashboard
      period, the selected account and the trade chart's timeframe,
      Position/Details overlays and hidden account name persist in
      `<data>/config.json`; a second launch brings the running window forward
      instead of opening another copy. `S`

## 4. Prop trading (P1)

Today there is target/DD/phases and the rules that most often fail challenges:

- [x] **Consistency rule** (max share of one day in profit) and minimum trading
      days, measured over the current phase. `M`
- [x] **Max open positions** as a prop rule — counted from the journal's open
      trades. `S`
- [x] **News and weekend rules** — a trade opened within N minutes of a
      high-impact event in one of the instrument's currencies, and a position
      held across Saturday, counted per phase. The calendar comes from the
      source picked in the news settings (ForexFactory by default, or
      TradingView) and is cached in the journal. `M`
- [x] **Payouts / profit split and challenge ROI** including the cost of the
      attempt — what was actually earned on the prop. `M`
- [x] **Automatic phase transition** challenge1 → challenge2 → proplive when the
      target is hit (`kind` is set by hand today). `S`
- [x] **Breach simulator** — "if today were −2%, the challenge would fail":
      the daily and drawdown room left after a hypothetical loss. `S`
- [x] **Attempt history** pass/fail per phase, kept across promotions. `M`

## 5. AI / MCP

- [x] **MCP tools for accounts/prop rules, screenshots and reading day notes** —
      writing exists, reading does not; reports could be exposed as MCP
      resources. `S–M`
- [x] **"Ask Claude about this trade" button** — copies a ready prompt with the
      trade id; `save_trade_feedback` exists but there is no entry point in the
      UI. `S`
- [x] **Diff context "what changed since the last review"** — the previous
      report now arrives with its period, summary, scores and action plan, next
      to the previous period's stats. `S`

## 6. UX and desktop

- [x] **i18n RU/EN** — the interface switches between English (the default) and
      Russian from Settings → General; dates and numbers follow the choice,
      while API errors, news and AI reports stay English. `M`
- [x] **Tray** — closing the window hides it; the tray menu reopens it or quits,
      launching the exe again also brings it forward, and the watcher keeps
      syncing. `M`
- [ ] **Exe auto-update** (version check) — if it is distributed to other
      machines. `M`
- [x] **Hotkeys / command palette**, quick trade entry. `S`

## 7. Engineering (P0, but invisible)

- [x] **Logs to a file** — today stderr only, and in a GUI build it goes nowhere;
      a crash on someone else's machine leaves nothing. `S`
- [x] **CI** — `cargo test` + `clippy` + `npm run build` on every push. `S`
- [x] **Versioned migrations** (`user_version`) instead of idempotent `ALTER`s in
      `migrate` + a backup before migrating. `M`
- [x] **Frontend tests** — Vitest covers the formatting layer (`web/src/lib`). `S`
- [ ] **Live checks of the macOS/Linux builds** — needs those machines. `M`

## What not to do

Your own chart terminal, a backtest engine, a social network/leaderboards, a
cloud with accounts. That is a different product and it would kill support.

## Known limits

- Full rebuild re-exports the bridge's charts with the current timeframes,
  candle counts and history depth. The EA writes its charts once, so for EA
  trades the settings only apply to new ones.
- The bridge cannot see the stop a trade had when it was closed by hand, so the
  stop-move flag can miss those; that is what **Both** is for.
- Durable UI state belongs in `config.json`. `localStorage` resets because the
  desktop window is served on a random port each launch.

## What to pick next

1. **Exe auto-update** (`M`) — check a release feed, download, replace the exe
   and restart. Until then the installed copy drifts behind the repo and every
   update is a manual `update-tjr.cmd`.
2. **macOS/Linux builds** (`M`) — needs the machines or CI runners; WebKitGTK on
   Linux, and MT5 stays Windows-only, so those platforms mean manual trades and
   CSV import.
