export type Direction = 'long' | 'short'
export type Verdict = 'edge' | 'leaking' | 'breakeven' | 'unproven'

export interface Journal {
  setup: string | null
  emotions: string[]
  mistakes: string[]
  notes: string | null
  rating: number | null
  followed_plan: boolean | null
  ai_feedback: string | null
  ai_feedback_at: string | null
}

export interface Trade {
  id: number
  account_id: number
  source: 'mt5' | 'manual'
  symbol: string
  instrument: string
  direction: Direction
  status: 'open' | 'closed'
  volume: number
  open_time: string
  close_time: string | null
  entry_price: number
  exit_price: number | null
  initial_sl: number | null
  initial_tp: number | null
  final_sl: number | null
  final_tp: number | null
  risk_sl: number | null
  sl_source: 'entry' | 'added' | 'close' | null
  sl_delay_seconds: number | null
  close_reason: string | null
  commission: number
  swap: number
  gross_pnl: number
  net_pnl: number
  floating_pnl: number | null
  r_multiple: number | null
  points: number | null
  mfe_points: number | null
  mae_points: number | null
  holding_seconds: number | null
  session: string | null
  journal: Journal
  screenshot_count: number
}

export interface Deal {
  ticket: number
  time: string
  type: string
  entry: string
  volume: number
  price: number
  sl: number | null
  tp: number | null
  profit: number
  commission: number
  swap: number
  reason: string | null
}

export interface Screenshot {
  id: number
  url: string
  caption: string | null
  created_at: string
}

/** [unix seconds UTC, open, high, low, close] per bar, exported by the EA. */
export type Candle = [number, number, number, number, number]

export interface CandleSeries {
  period: string
  candles: Candle[]
}

export interface TradeDetail extends Trade {
  screenshots: Screenshot[]
  account: { id: number; name: string; currency: string; login: string | null }
  deals: Deal[]
  flags: Flag[]
  candles: CandleSeries[]
}

export interface Summary {
  trades: number
  wins: number
  losses: number
  breakeven: number
  win_rate: number | null
  net_pnl: number
  gross_profit: number
  gross_loss: number
  profit_factor: number | null
  expectancy: number | null
  avg_win: number | null
  avg_loss: number | null
  payoff_ratio: number | null
  largest_win: number | null
  largest_loss: number | null
  avg_r: number | null
  total_r: number | null
  trades_with_r: number
  avg_hold_win_min: number | null
  avg_hold_loss_min: number | null
  max_consecutive_wins: number
  max_consecutive_losses: number
  max_drawdown: number
  long_trades: number
  short_trades: number
}

export interface Group {
  key: string
  trades: number
  win_rate: number | null
  net_pnl: number
  profit_factor: number | null
  expectancy: number | null
  avg_r: number | null
  avg_win: number | null
  avg_loss: number | null
}

export interface Insight {
  scope: string
  kind: 'positive' | 'negative' | 'neutral'
  code: string
  text: string
  vars: Record<string, unknown>
  impact: number
}

export type Severity = 'high' | 'medium' | 'low'

export interface Flag {
  code: string
  title: string
  severity: Severity
  description: string
  trade_ids: number[]
  cost: number
  count: number
  extra: Record<string, unknown>
}

export interface EquityPoint {
  time: string
  trade_id: number
  pnl: number
  equity: number
}

export interface RPoint {
  time: string
  trade_id: number
  r: number
  total_r: number
}

export interface MonteCarloBucket {
  key: string
  paths: number
}

export interface MonteCarlo {
  enough: boolean
  trades: number
  paths?: number
  horizon?: number
  risk_pct: number
  ruin_pct: number
  risk_of_ruin?: number
  dd_p50?: number
  dd_p95?: number
  final_p5?: number
  final_p50?: number
  buckets?: MonteCarloBucket[]
  r_curve: RPoint[]
}

export interface DailyPoint {
  date: string
  net_pnl: number
  trades: number
  wins: number
  losses: number
}

export interface ReportBrief {
  id: number
  title: string
  created_at: string
  summary: string
  action_plan: string[]
}

export interface AccountMoney {
  balance: number
  equity: number
  floating: number
  deposits: number
  withdrawals: number
  net_deposits: number
  trading_pnl: number
  net_pnl: number
  return_pct: number | null
  reconciled: boolean
  as_of: string | null
}

export type AccountKind = 'challenge1' | 'challenge2' | 'proplive' | 'real' | 'demo'

export interface PropMetrics {
  initial_balance: number
  balance: number
  profit: number
  target_amount: number | null
  target_progress: number | null
  target_hit: boolean | null
  dd_mode: 'static' | 'trailing'
  dd_reference: number
  dd_limit: number | null
  dd_used: number
  dd_remaining: number | null
  dd_breached: boolean | null
  peak_balance: number
  daily_start: number
  daily_used: number
  daily_limit: number | null
  daily_remaining: number | null
  daily_breached: boolean | null
  consistency: number | null
  consistency_limit: number | null
  consistency_breached: boolean | null
  trading_days: number
  min_days: number | null
  min_days_met: boolean | null
  payout: number | null
  attempt_cost: number | null
  attempt_roi: number | null
  open_positions: number
  max_positions: number | null
  positions_ok: boolean | null
  news_minutes: number | null
  news_violations: number | null
  news_ok: boolean | null
  weekend_rule: boolean | null
  weekend_violations: number | null
  weekend_ok: boolean | null
}

export interface ChallengeAttempt {
  phase: AccountKind
  started_at: string | null
  ended_at: string
  result: 'passed' | 'failed'
  balance: number | null
}

export interface AccountRow extends AccountMoney {
  id: number
  source: string
  name: string
  broker: string | null
  login: string | null
  currency: string
  trade_mode: string | null
  kind: AccountKind | null
  challenge: string | null
  initial_balance: number | null
  target_pct: number | null
  max_dd_pct: number | null
  daily_dd_pct: number | null
  dd_mode: 'static' | 'trailing' | null
  consistency_pct: number | null
  min_days: number | null
  profit_split_pct: number | null
  challenge_cost: number | null
  max_positions: number | null
  news_minutes: number | null
  weekend_rule: boolean | null
  archived: boolean
  closed_trades: number
  prop: PropMetrics | null
  attempts: ChallengeAttempt[]
}

export interface AccountGroup {
  key: 'prop_phase' | 'prop_live' | 'real' | 'demo' | 'unclassified' | 'archive'
  label: string
  currency: string | null
  accounts: number
  balance: number
  equity: number
  floating: number
  net_pnl: number
  trading_pnl: number
}

export interface AccountOverview {
  accounts: AccountRow[]
  total: (AccountMoney & { currency: string; accounts: number }) | null
  groups: AccountGroup[]
}

export interface BalancePoint {
  time: string
  balance: number
  change: number
  kind: 'open' | 'trade' | 'cash'
}

export interface HeatmapCell {
  weekday: number
  hour: number
  trades: number
  wins: number
  win_rate: number | null
  net_pnl: number
}

export interface HistogramBucket {
  key: string
  trades: number
}

export interface UnderwaterPoint {
  time: string
  drawdown: number
}

export interface DrawdownStats {
  max_drawdown: number
  current_drawdown: number
  recovery_days: number | null
  longest_days: number | null
  longest_from: string | null
  longest_to: string | null
  underwater: UnderwaterPoint[]
}

export interface ExcursionGroup {
  key: string
  trades: number
  capture: number | null
  avg_mfe: number | null
  avg_mae: number | null
  left_points: number
}

export interface ExcursionStats {
  trades: number
  capture: number | null
  avg_mfe: number | null
  avg_mae: number | null
  left_points: number
  by_instrument: ExcursionGroup[]
  by_setup: ExcursionGroup[]
}

export interface MistakeCost {
  trades: number
  net_pnl: number
  by_flag: { code: string; title: string; count: number; cost: number }[]
  trend: { date: string; net_pnl: number }[]
}

export interface MacroWindow {
  first: Summary
  last: Summary
}

export interface Dashboard {
  period: { from: string | null; to: string | null }
  account: AccountOverview
  balance: BalancePoint[]
  previous: (Summary & { from: string; to: string; by_setup?: Group[] }) | null
  today: {
    net_pnl: number
    trades: number
    floating: number
    limit_trades: number
    limit_loss: number | null
    trade_limit_hit: boolean
    loss_limit_hit: boolean
  }
  week: {
    from: string
    net_pnl: number
    trades: number
    avg_r: number | null
    goal_pct: number
    goal_money: number | null
    trade_goal: number
    min_avg_r: number
    note_streak: number
  }
  health: {
    ea_silent_hours: number | null
    unnoted_trades: number
  }
  summary: Summary
  equity: EquityPoint[]
  daily: DailyPoint[]
  by_instrument: Group[]
  by_session: Group[]
  by_setup: Group[]
  heatmap: HeatmapCell[]
  macro: MacroWindow
  r_histogram: HistogramBucket[]
  drawdown: DrawdownStats
  excursions: ExcursionStats
  insights: Insight[]
  flags: Flag[]
  mistake_cost: MistakeCost
  open_trades: number
  latest_report: ReportBrief | null
}

export interface CalendarDay {
  date: string
  in_month: boolean
  net_pnl: number
  trades: number
  wins: number
  losses: number
  win_rate: number | null
  has_note: boolean
  mood: string | null
}

export interface CalendarMonth {
  year: number
  month: number
  timezone: string
  summary: Pick<Group, 'trades' | 'win_rate' | 'net_pnl' | 'profit_factor' | 'expectancy' | 'avg_r'>
  trading_days: number
  green_days: number
  red_days: number
  best_day: CalendarDay | null
  worst_day: CalendarDay | null
  max_abs_day: number
  weeks: { week_start: string; days: CalendarDay[]; net_pnl: number; trades: number; trading_days: number }[]
}

export interface DayNote {
  date: string
  pre_session_plan: string | null
  post_session_review: string | null
  mood: string | null
  rules_followed: boolean | null
}

export interface DayDetail {
  date: string
  summary: Summary
  trades: Trade[]
  note: DayNote
}

export interface InstrumentSection {
  symbol: string
  verdict: Verdict
  headline: string
  doing_well: string[]
  going_wrong: string[]
  improvements: string[]
  rules: string[]
}

export interface InstrumentCard {
  instrument: string
  verdict: Verdict
  stats: Summary
  sessions: Group[]
  directions: Group[]
  insights: Insight[]
  flags: Flag[]
}

export interface InstrumentDetail {
  instrument: string
  verdict: Verdict
  stats: Summary
  equity: EquityPoint[]
  breakdowns: Record<string, Group[]>
  insights: Insight[]
  flags: Flag[]
  size: SizeSpec | null
  ai: (InstrumentSection & { report_id: number; report_title: string; created_at: string }) | null
}

/** What the position size calculator needs: money per point for one lot. */
export interface SizeSpec {
  point: number
  tick_size: number
  tick_value: number
  point_value: number
  currency: string | null
  balance: number | null
}

export interface ReportListItem {
  id: number
  created_at: string
  kind: string
  symbol: string | null
  period_start: string | null
  period_end: string | null
  title: string
  summary: string
  source: string
  action_plan: string[]
  instruments: string[]
}

export interface ReportContent {
  kind: string
  title: string
  summary: string
  strengths: string[]
  weaknesses: string[]
  psychology: string[]
  action_plan: string[]
  instruments: InstrumentSection[]
  progress_vs_previous: string | null
  discipline_score: number | null
}

export interface Report extends Omit<ReportListItem, 'action_plan' | 'instruments'> {
  content: ReportContent
}

export interface Account {
  id: number
  name: string
  source: string
  login: string | null
  server: string | null
  currency: string
  balance: number | null
  equity: number | null
  margin_mode: string | null
  trade_mode: string | null
  ea_seen_at: string | null
  last_sync_at: string | null
}

export interface SyncResult {
  status: 'ok' | 'no_folder' | 'error'
  folder: string | null
  message: string | null
  finished_at: string
  accounts: { login: string; name: string; new_deals: number; trades_rebuilt: number; ea_seen_at: string | null }[]
}

export interface Status {
  version: string
  mt5_source: 'ea' | 'bridge' | 'both'
  mt5_folder: string | null
  mt5_folder_exists: boolean
  mt5_bridge_folder: string
  mt5_bridge_exists: boolean
  bridge: { supported: boolean; running?: boolean; message?: string; offset?: number; last_pass?: number }
  accounts: Account[]
  last_sync: SyncResult | null
  demo: boolean
}

export interface SessionDef {
  name: string
  start: number
  end: number
  timezone: string
}

export interface PlaybookEntry {
  setup: string
  rules: string
  checklist: string[]
}

export interface Settings {
  display_timezone: string
  sessions: SessionDef[]
  revenge_minutes: number
  max_trades_per_day: number
  max_daily_loss_pct: number
  weekly_goal_pct: number
  weekly_trade_goal: number
  weekly_min_avg_r: number
  early_exit_capture: number
  trading_rules: string
  playbook: PlaybookEntry[]
  broker_time_mode: 'auto' | 'fixed'
  mt5_source: 'ea' | 'bridge' | 'both'
  mt5_timeframes: string[]
  mt5_candles_before: number
  mt5_candles_after: number
  mt5_sync_days: number
  fx_rates: Record<string, number>
  news_notify_minutes: number
  news_tray_minutes: number
  news_source: 'forexfactory' | 'tradingview'
}

export type PeriodRange =
  | { kind: 'preset'; value: 'week' | 'month' | 'quarter' | 'year' | 'all' }
  | { kind: 'custom'; from: string; to: string }

/** `<data>/config.json`: UI state that should survive a restart. */
export interface Prefs {
  period: PeriodRange | null
  account_id: number | null
  account_group: string | null
  collapsed_groups: string[]
  chart_tf: string | null
  chart_position: boolean | null
  chart_details: boolean | null
  chart_private: boolean | null
  chart_planned_tp: boolean | null
  language: 'en' | 'ru' | null
  montecarlo_risk: number | null
  news_range: 'day' | 'week' | 'all' | null
  news_impacts: string[] | null
  news_currency: string | null
  news_currencies: string[] | null
}

export type Tags = Record<'setup' | 'emotion' | 'mistake', string[]>

export interface McpConfig {
  claude_code: string
  claude_desktop: unknown
  claude_desktop_config_path: string
  prompts: string[]
}

export interface NewsEvent {
  id: number
  title: string
  country: string
  impact: string
  time: string
  forecast: string | null
  previous: string | null
  actual: string | null
  details: string | null
}

export interface NewsFeed {
  updated_at: string | null
  events: NewsEvent[]
  error: string | null
}
