import { keepPreviousData, useQuery } from '@tanstack/react-query'
import clsx from 'clsx'
import {
  AlertTriangle,
  ArrowRight,
  BadgeCheck,
  CalendarDays,
  CheckCircle2,
  Clock,
  Crosshair,
  Flag,
  Landmark,
  Layers,
  LineChart,
  Scale,
  Sparkles,
  Target,
  TrendingDown,
  TrendingUp,
  Wallet,
} from 'lucide-react'
import { Fragment, useState } from 'react'
import { Link } from 'react-router-dom'
import { BalanceChart, BreakdownBars, DailyBars, EquityChart, Sparkline, UnderwaterChart, WinRing } from '../components/charts'
import { Card, Badge, Delta, Empty, ErrorBox, InsightRow, PageHeader, PeriodPicker, Pnl, SeverityBadge, Skeleton, Stat, compactInputCls } from '../components/ui'
import { api } from '../lib/api'
import { KIND_LABELS, useAccount } from '../lib/account'
import { ago, currency, dt, minutes, money, pct, pnlClass, ratio, rMult } from '../lib/format'
import { usePeriod } from '../lib/period'
import type { AccountRow, Dashboard, DrawdownStats, ExcursionGroup, ExcursionStats, HeatmapCell, HistogramBucket, MistakeCost } from '../lib/types'

const signedRatio = (d: number) => `${d > 0 ? '+' : '−'}${Math.abs(d).toFixed(2)}`

const WEEKDAY_LABELS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']

function HeatmapCard({ cells }: { cells: HeatmapCell[] }) {
  const max = Math.max(...cells.map((c) => Math.abs(c.net_pnl)), 1)
  const cell = (w: number, h: number) => cells.find((c) => c.weekday === w && c.hour === h)
  return (
    <Card title="Weekday × hour" icon={Clock}>
      <div className="overflow-x-auto">
        <div className="min-w-[600px]">
          <div className="grid gap-px" style={{ gridTemplateColumns: '2.5rem repeat(24, minmax(0, 1fr))' }}>
            <span />
            {Array.from({ length: 24 }, (_, h) => (
              <span key={h} className="pb-1 text-center text-[10px] text-muted">
                {h % 3 === 0 ? h : ''}
              </span>
            ))}
            {WEEKDAY_LABELS.map((day, w) => (
              <Fragment key={day}>
                <span className="pr-2 text-right text-[11px] leading-5 text-muted">{day}</span>
                {Array.from({ length: 24 }, (_, h) => {
                  const c = cell(w, h)
                  return (
                    <span
                      key={h}
                      className={clsx('h-5 rounded-sm', c ? (c.net_pnl >= 0 ? 'bg-pos' : 'bg-neg') : 'bg-surface-3/50')}
                      style={c ? { opacity: 0.18 + 0.82 * (Math.abs(c.net_pnl) / max) } : undefined}
                      title={
                        c
                          ? `${day} ${String(h).padStart(2, '0')}:00 · ${c.trades} trades · ${money(c.net_pnl)} · ${pct(c.win_rate)} wins`
                          : `${day} ${String(h).padStart(2, '0')}:00 · no trades`
                      }
                    />
                  )
                })}
              </Fragment>
            ))}
          </div>
          <p className="mt-2 text-[11px] text-muted">
            Net P&L by open hour in your display timezone. Green is profit, red is loss; darker means larger. Hover a cell for
            trades and win rate.
          </p>
        </div>
      </div>
    </Card>
  )
}

function DashboardSkeleton() {
  return (
    <div className="space-y-4">
      <div className="grid gap-4 lg:grid-cols-3">
        <Skeleton className="h-52 lg:col-span-2" />
        <Skeleton className="h-52" />
      </div>
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
        {Array.from({ length: 5 }, (_, i) => (
          <Skeleton key={i} className="h-24" />
        ))}
      </div>
      <Skeleton className="h-80" />
    </div>
  )
}

function AccountHero({ data, className }: { data: Dashboard; className?: string }) {
  const total = data.account.total
  if (!total) {
    return (
      <Card title="Account balance" icon={Landmark} className={className}>
        <p className="text-sm text-muted">
          Your balance appears here once the TradeJournalSync EA reports from MT5. <Link to="/settings" className="text-accent hover:underline">Set it up</Link>
        </p>
      </Card>
    )
  }
  const ccy = total.currency
  const main = data.account.accounts.find((a) => a.currency === ccy)
  const metrics = [
    { label: 'Equity', value: currency(total.equity, ccy), tone: undefined },
    { label: 'Open P&L', value: money(total.floating), tone: pnlClass(total.floating) },
    { label: 'Today', value: money(data.today.net_pnl), tone: pnlClass(data.today.net_pnl), sub: `${data.today.trades} closed` },
    {
      label: 'All-time return',
      value: total.return_pct === null ? '—' : `${total.return_pct > 0 ? '+' : total.return_pct < 0 ? '−' : ''}${Math.abs(total.return_pct * 100).toFixed(2)}%`,
      tone: pnlClass(total.return_pct),
      sub: money(total.trading_pnl),
    },
  ]
  return (
    <section
      className={clsx(
        'relative overflow-hidden rounded-2xl border border-border bg-gradient-to-br from-accent/[0.14] via-surface-2/80 to-surface p-5 shadow-[inset_0_1px_0_0_rgb(255_255_255/0.05)]',
        className,
      )}
    >
      <div className="pointer-events-none absolute -top-24 -right-24 size-72 rounded-full bg-accent/10 blur-3xl" aria-hidden />
      <div className="relative flex flex-wrap items-start justify-between gap-3">
        <div className="flex items-center gap-3">
          <span className="grid size-10 place-items-center rounded-xl bg-accent/15 text-accent ring-1 ring-accent/25">
            <Wallet size={18} aria-hidden />
          </span>
          <div>
            <div className="text-sm font-medium text-ink-2">Account balance</div>
            <div className="text-xs text-muted">
              {main ? `${main.broker ?? 'MT5'} · ${main.login}` : `${total.accounts} accounts`}
              {main?.trade_mode && ` · ${main.trade_mode}`}
              {main?.kind && ` · ${KIND_LABELS[main.kind]}`}
              {main?.challenge && ` · ${main.challenge}`}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-2 text-xs text-muted">
          {total.reconciled && (
            <span className="inline-flex items-center gap-1 rounded-full bg-pos/12 px-2 py-0.5 font-medium text-pos ring-1 ring-pos/20" title="The journal's own calculation lands exactly on the balance MT5 reports">
              <BadgeCheck size={13} aria-hidden /> Matches MT5
            </span>
          )}
          <span className="inline-flex items-center gap-1">
            <Clock size={12} aria-hidden /> {ago(total.as_of)}
          </span>
        </div>
      </div>

      <div className="relative mt-4 grid items-end gap-4 md:grid-cols-[auto_minmax(0,1fr)]">
        <div>
          <div className="num text-4xl font-semibold tracking-tight sm:text-[2.75rem]">{currency(total.balance, ccy)}</div>
          <div className="mt-1 text-xs text-muted">
            Deposited {currency(total.deposits, ccy)}
            {total.withdrawals > 0 && ` · withdrawn ${currency(total.withdrawals, ccy)}`}
          </div>
        </div>
        <div className="min-w-0 md:pl-6" aria-label="Balance over the selected range">
          <Sparkline data={data.balance} />
        </div>
      </div>

      <dl className="relative mt-4 grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-4">
        {metrics.map((m) => (
          <div key={m.label} className="bg-surface/80 px-3.5 py-2.5 backdrop-blur">
            <dt className="text-[11px] font-medium text-muted">{m.label}</dt>
            <dd className={clsx('num mt-0.5 text-sm font-semibold', m.tone)}>
              {m.value}
              {m.sub && <span className="ml-1.5 text-xs font-normal text-muted">{m.sub}</span>}
            </dd>
          </div>
        ))}
      </dl>
    </section>
  )
}

function PropPanel({ account }: { account: AccountRow }) {
  const [stress, setStress] = useState('2')
  const p = account.prop
  if (!p) return null
  const lossPct = Number(stress)
  const loss = Number.isFinite(lossPct) && lossPct > 0 ? (lossPct / 100) * p.initial_balance : 0
  const dailyLeft = p.daily_limit === null ? null : p.daily_limit - (p.daily_used + loss)
  const ddLeft = p.dd_limit === null ? null : p.dd_limit - (p.dd_used + loss)
  const dailyFail = dailyLeft !== null && dailyLeft <= 1e-9
  const ddFail = ddLeft !== null && ddLeft <= 1e-9
  const bars: { label: string; value: number; limit: number; text: string; bar: string; flag: string; tone: 'pos' | 'neg' | 'accent' | 'warn' }[] = []
  if (p.target_amount !== null && p.target_amount > 0) {
    bars.push({
      label: 'Profit target',
      value: Math.max(p.profit, 0),
      limit: p.target_amount,
      text: `${money(p.profit)} of ${money(p.target_amount)}`,
      bar: p.target_hit ? 'bg-pos' : 'bg-accent',
      flag: p.target_hit ? 'Hit' : pct(p.target_progress),
      tone: p.target_hit ? 'pos' : 'accent',
    })
  }
  if (p.dd_limit !== null) {
    bars.push({
      label: `Max drawdown · ${p.dd_mode}`,
      value: Math.max(p.dd_used, 0),
      limit: p.dd_limit,
      text: `${money(Math.max(p.dd_used, 0))} used · ${money(p.dd_remaining)} left`,
      bar: p.dd_breached ? 'bg-neg' : 'bg-warn',
      flag: p.dd_breached ? 'Breached' : 'OK',
      tone: p.dd_breached ? 'neg' : 'warn',
    })
  }
  if (p.daily_limit !== null) {
    bars.push({
      label: 'Daily drawdown',
      value: Math.max(p.daily_used, 0),
      limit: p.daily_limit,
      text: `${money(Math.max(p.daily_used, 0))} used · ${money(p.daily_remaining)} left`,
      bar: p.daily_breached ? 'bg-neg' : 'bg-warn',
      flag: p.daily_breached ? 'Breached' : 'OK',
      tone: p.daily_breached ? 'neg' : 'warn',
    })
  }
  if (p.consistency_limit !== null && p.consistency_limit > 0) {
    bars.push({
      label: 'Consistency',
      value: p.consistency ?? 0,
      limit: p.consistency_limit,
      text:
        p.consistency === null
          ? `No profit yet · max ${pct(p.consistency_limit)} from one day`
          : `${pct(p.consistency)} from the best day · max ${pct(p.consistency_limit)}`,
      bar: p.consistency_breached ? 'bg-neg' : 'bg-accent',
      flag: p.consistency === null ? '—' : p.consistency_breached ? 'Breached' : 'OK',
      tone: p.consistency_breached ? 'neg' : 'accent',
    })
  }
  if (p.min_days !== null && p.min_days > 0) {
    bars.push({
      label: 'Trading days',
      value: p.trading_days,
      limit: p.min_days,
      text: `${p.trading_days} of ${p.min_days} days`,
      bar: p.min_days_met ? 'bg-pos' : 'bg-warn',
      flag: p.min_days_met ? 'Met' : 'Open',
      tone: p.min_days_met ? 'pos' : 'warn',
    })
  }
  const label = account.challenge ?? (account.kind ? KIND_LABELS[account.kind] : account.name)
  return (
    <Card title={`Prop rules · ${label}`} icon={Target}>
      {bars.length === 0 ? (
        <p className="text-sm text-muted">Set the initial balance and rule percentages in the account settings.</p>
      ) : (
        <div className="grid gap-4 sm:grid-cols-3">
          {bars.map((b) => (
            <div key={b.label}>
              <div className="flex items-center justify-between gap-2 text-xs">
                <span className="text-muted">{b.label}</span>
                <Badge tone={b.tone}>{b.flag}</Badge>
              </div>
              <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-surface-3" aria-hidden>
                <div className={clsx('h-full rounded-full', b.bar)} style={{ width: `${Math.min(100, (b.value / b.limit) * 100)}%` }} />
              </div>
              <div className="mt-1 text-xs text-muted">{b.text}</div>
            </div>
          ))}
        </div>
      )}
      {(p.daily_limit !== null || p.dd_limit !== null) && (
        <div className="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          <span>If today loses</span>
          <input
            className={clsx(compactInputCls, 'w-14 px-2 py-1 text-xs')}
            inputMode="decimal"
            value={stress}
            onChange={(e) => setStress(e.target.value)}
            aria-label="Hypothetical loss today in percent"
          />
          <span>%:</span>
          {dailyLeft !== null && (
            <span className={dailyFail ? 'text-neg' : undefined}>daily {dailyFail ? 'breach' : `${money(dailyLeft)} left`}</span>
          )}
          {ddLeft !== null && (
            <span className={ddFail ? 'text-neg' : undefined}>· max drawdown {ddFail ? 'breach' : `${money(ddLeft)} left`}</span>
          )}
        </div>
      )}
      {(p.payout !== null || p.attempt_cost !== null) && (
        <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
          Payout {p.payout === null ? '—' : currency(p.payout, account.currency)}
          {p.attempt_cost !== null && <> · fee {currency(p.attempt_cost, account.currency)}</>}
          {p.attempt_roi !== null && (
            <>
              {' '}
              · ROI {p.attempt_roi > 0 ? '+' : ''}
              {pct(p.attempt_roi)}
            </>
          )}
        </div>
      )}
      <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
        Balance {currency(p.balance, account.currency)} · peak {currency(p.peak_balance, account.currency)} · rules from{' '}
        {currency(p.initial_balance, account.currency)}
      </div>
      {account.attempts.length > 0 && (
        <div className="mt-3 border-t border-border pt-3 text-xs">
          <div className="mb-1 font-medium text-ink-2">Past attempts</div>
          <ul className="space-y-0.5 text-muted">
            {account.attempts.map((a, i) => (
              <li key={i} className="flex flex-wrap justify-between gap-x-3">
                <span>
                  {KIND_LABELS[a.phase]} ·{' '}
                  <span className={a.result === 'passed' ? 'text-pos' : 'text-neg'}>{a.result}</span>
                </span>
                <span>
                  {dt(a.ended_at)} · {currency(a.balance, account.currency)}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </Card>
  )
}

function WinLossCard({ data }: { data: Dashboard }) {
  const s = data.summary
  const maxLeg = Math.max(Math.abs(s.avg_win ?? 0), Math.abs(s.avg_loss ?? 0), 1)
  return (
    <Card title="Wins & losses" icon={Target}>
      <div className="flex items-center gap-5">
        <WinRing summary={s} />
        <ul className="space-y-2 text-sm">
          {[
            ['Wins', s.wins, 'bg-pos'],
            ['Losses', s.losses, 'bg-neg'],
            ['Breakeven', s.breakeven, 'bg-muted'],
          ].map(([label, n, dot]) => (
            <li key={label as string} className="flex items-center gap-2">
              <span className={clsx('size-2.5 rounded-full', dot as string)} aria-hidden />
              <span className="text-ink-2">{label}</span>
              <span className="num ml-auto pl-4 font-semibold">{n}</span>
            </li>
          ))}
          <li className="pt-1 text-xs text-muted">
            Streaks: {s.max_consecutive_wins}W / {s.max_consecutive_losses}L
          </li>
        </ul>
      </div>
      <div className="mt-4 space-y-2">
        {[
          ['Avg win', s.avg_win, 'bg-pos'],
          ['Avg loss', s.avg_loss, 'bg-neg'],
        ].map(([label, v, bar]) => (
          <div key={label as string} className="grid grid-cols-[4.5rem_minmax(0,1fr)_4.5rem] items-center gap-2 text-xs">
            <span className="text-muted">{label}</span>
            <div className="h-2 rounded-full bg-surface-3" aria-hidden>
              <div className={clsx('h-full rounded-full', bar as string)} style={{ width: `${(Math.abs((v as number) ?? 0) / maxLeg) * 100}%` }} />
            </div>
            <span className="num text-right text-ink-2">{money(v as number | null)}</span>
          </div>
        ))}
        <div className="text-xs text-muted">
          Payoff ratio <span className="num text-ink-2">{ratio(s.payoff_ratio)}</span>
          {s.payoff_ratio !== null && s.payoff_ratio > 0 && (
            <> · breakeven win rate <span className="num text-ink-2">{pct(1 / (1 + s.payoff_ratio))}</span></>
          )}
        </div>
      </div>
    </Card>
  )
}

function RHistogram({ buckets }: { buckets: HistogramBucket[] }) {
  const max = Math.max(...buckets.map((b) => b.trades), 1)
  return (
    <div>
      <div className="flex items-end gap-1.5" style={{ height: 120 }}>
        {buckets.map((b, i) => (
          <div
            key={b.key}
            className="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1"
            title={`${b.key}: ${b.trades} trades`}
          >
            <span className="num text-[10px] text-muted">{b.trades || ''}</span>
            <div
              className={clsx('w-full rounded-t-sm', i < 4 ? 'bg-neg' : 'bg-pos')}
              style={{ height: `${(b.trades / max) * 90}%` }}
            />
          </div>
        ))}
      </div>
      <div className="mt-1 flex gap-1.5">
        {buckets.map((b) => (
          <span key={b.key} className="min-w-0 flex-1 truncate text-center text-[10px] text-muted">
            {b.key}
          </span>
        ))}
      </div>
      <p className="mt-2 text-[11px] text-muted">
        Closed trades with a stop, by R multiple. Trades without a stop are not shown.
      </p>
    </div>
  )
}

function DrawdownCard({ stats }: { stats: DrawdownStats }) {
  const days = (v: number | null) => (v === null ? '—' : `${v.toFixed(1)} d`)
  return (
    <div>
      <UnderwaterChart data={stats.underwater} height={160} />
      <dl className="mt-3 grid grid-cols-3 gap-2 border-t border-border pt-3 text-xs">
        <div>
          <dt className="text-muted">Max</dt>
          <dd className="num text-neg">{money(-stats.max_drawdown)}</dd>
        </div>
        <div>
          <dt className="text-muted">Recovered in</dt>
          <dd className="num">{days(stats.recovery_days)}</dd>
        </div>
        <div>
          <dt className="text-muted">Longest</dt>
          <dd className="num">{days(stats.longest_days)}</dd>
        </div>
      </dl>
      <p className="mt-2 text-[11px] text-muted">
        Distance below the running peak per closed trade. "Recovered in" is the time from the peak before the deepest fall
        back to it.
      </p>
    </div>
  )
}

function ExcursionCard({ stats }: { stats: ExcursionStats }) {
  const list = (title: string, groups: ExcursionGroup[]) => (
    <div>
      <div className="mb-2 text-[11px] font-semibold tracking-wider text-muted uppercase">{title}</div>
      {groups.length === 0 ? (
        <p className="text-xs text-muted">Not enough trades with excursion data.</p>
      ) : (
        <ul className="space-y-1.5">
          {groups.map((g) => (
            <li key={g.key} className="grid grid-cols-[minmax(0,1fr)_3.5rem_4.5rem] items-center gap-2 text-xs">
              <span className="truncate text-ink-2" title={g.key}>
                {g.key}
              </span>
              <span className="num text-right">{pct(g.capture)}</span>
              <span className="num text-right text-muted">{g.left_points.toFixed(0)} pts</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
  const metrics = [
    ['Winners keep', pct(stats.capture)],
    ['Avg MFE', stats.avg_mfe === null ? '—' : `${stats.avg_mfe.toFixed(0)} pts`],
    ['Avg MAE', stats.avg_mae === null ? '—' : `${stats.avg_mae.toFixed(0)} pts`],
    ['Left on the table', `${stats.left_points.toFixed(0)} pts`],
  ]
  return (
    <div>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        {metrics.map(([label, value]) => (
          <div key={label}>
            <dt className="text-[11px] text-muted">{label}</dt>
            <dd className="num mt-0.5 text-sm font-semibold text-ink-2">{value}</dd>
          </div>
        ))}
      </dl>
      <div className="mt-4 grid gap-4 sm:grid-cols-2">
        {list('By instrument', stats.by_instrument)}
        {list('By setup', stats.by_setup)}
      </div>
      <p className="mt-3 border-t border-border pt-3 text-[11px] text-muted">
        Capture is the share of the best open move that a winning trade kept. "Left on the table" sums the points a winner
        gave back from its peak. Points come from MT5 price excursions.
      </p>
    </div>
  )
}

function ComparisonCard({ data }: { data: Dashboard }) {
  const prev = data.previous
  if (!prev) return null
  const metrics = [
    { label: 'Net P&L', cur: data.summary.net_pnl, old: prev.net_pnl, fmt: money },
    { label: 'Win rate', cur: data.summary.win_rate, old: prev.win_rate, fmt: (v: number | null) => pct(v) },
    { label: 'Profit factor', cur: data.summary.profit_factor, old: prev.profit_factor, fmt: (v: number | null) => ratio(v) },
    { label: 'Expectancy', cur: data.summary.expectancy, old: prev.expectancy, fmt: money },
    { label: 'Avg R', cur: data.summary.avg_r, old: prev.avg_r, fmt: rMult },
    { label: 'Trades', cur: data.summary.trades, old: prev.trades, fmt: (v: number | null) => String(v ?? '—') },
  ]
  const prevSetups = new Map((prev.by_setup ?? []).map((g) => [g.key, g]))
  const setupKeys = new Set([...data.by_setup.map((g) => g.key), ...prevSetups.keys()])
  const setups = [...setupKeys]
    .map((key) => ({
      key,
      cur: data.by_setup.find((g) => g.key === key)?.net_pnl ?? 0,
      old: prevSetups.get(key)?.net_pnl ?? 0,
    }))
    .sort((a, b) => Math.abs(b.cur - b.old) - Math.abs(a.cur - a.old))
    .slice(0, 6)

  return (
    <div className="grid gap-5 lg:grid-cols-[minmax(0,1.4fr)_minmax(0,1fr)]">
      <div className="overflow-x-auto">
        <table className="w-full text-xs">
          <thead>
            <tr className="text-left text-muted">
              <th className="pb-2 font-medium">Metric</th>
              <th className="pb-2 text-right font-medium">This</th>
              <th className="pb-2 text-right font-medium">Previous</th>
              <th className="pb-2 text-right font-medium">Change</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border">
            {metrics.map((m) => {
              const change = m.cur === null || m.old === null ? null : m.cur - m.old
              return (
                <tr key={m.label}>
                  <td className="py-1.5 text-ink-2">{m.label}</td>
                  <td className="num py-1.5 text-right text-ink">{m.fmt(m.cur)}</td>
                  <td className="num py-1.5 text-right text-muted">{m.fmt(m.old)}</td>
                  <td className={clsx('num py-1.5 text-right', pnlClass(change))}>{change === null ? '—' : m.fmt(change)}</td>
                </tr>
              )
            })}
          </tbody>
        </table>
      </div>
      <div>
        <div className="mb-2 text-[11px] font-semibold tracking-wider text-muted uppercase">By setup · net P&L</div>
        {setups.length === 0 ? (
          <p className="text-xs text-muted">No tagged setups in either period.</p>
        ) : (
          <ul className="space-y-1.5">
            {setups.map((s) => (
              <li key={s.key} className="grid grid-cols-[minmax(0,1fr)_4rem_4rem] items-center gap-2 text-xs">
                <span className="truncate text-ink-2" title={s.key}>
                  {s.key}
                </span>
                <span className="num text-right text-ink">{money(s.cur)}</span>
                <span className={clsx('num text-right', pnlClass(s.cur - s.old))}>{money(s.cur - s.old)}</span>
              </li>
            ))}
          </ul>
        )}
        <p className="mt-2 text-[11px] text-muted">
          This period · change. The previous period has the same length and ends the day before this one.
        </p>
      </div>
    </div>
  )
}

function MistakeSummary({ data }: { data: MistakeCost }) {
  if (data.trades === 0) return null
  const max = Math.max(...data.trend.map((p) => Math.abs(p.net_pnl)), 1)
  return (
    <div className="mb-3 space-y-2 border-b border-border pb-3">
      <div className="flex items-baseline justify-between gap-2 text-xs">
        <span className="text-muted">{data.trades} flagged trades</span>
        <span className={clsx('num font-semibold', pnlClass(data.net_pnl))}>{money(data.net_pnl)}</span>
      </div>
      <div className="flex h-10 items-end gap-1" aria-label="Flagged trade P&L by week">
        {data.trend.map((p) => (
          <div
            key={p.date}
            title={`Week of ${p.date}: ${money(p.net_pnl)}`}
            className={clsx('flex-1 rounded-t-sm', p.net_pnl >= 0 ? 'bg-pos' : 'bg-neg')}
            style={{ height: `${Math.max(6, (Math.abs(p.net_pnl) / max) * 100)}%` }}
          />
        ))}
      </div>
      <p className="text-[11px] text-muted">
        Flagged trade P&L by week. A trade is counted once even when several flags name it.
      </p>
    </div>
  )
}

function LimitsBanner({ today }: { today: Dashboard['today'] }) {
  if (!today.trade_limit_hit && !today.loss_limit_hit) return null
  const reasons = [
    today.loss_limit_hit && `today is ${money(today.net_pnl)}, your loss limit is ${money(today.limit_loss ?? 0)}`,
    today.trade_limit_hit && `you have closed ${today.trades} of ${today.limit_trades} trades today`,
  ].filter(Boolean)
  const loss = today.loss_limit_hit
  return (
    <div
      className={clsx(
        'flex items-start gap-2 rounded-xl border px-3 py-2 text-sm text-ink',
        loss ? 'border-neg/30 bg-neg/10' : 'border-warn/30 bg-warn/10',
      )}
    >
      <AlertTriangle size={16} className={clsx('mt-0.5 shrink-0', loss ? 'text-neg' : 'text-warn')} aria-hidden />
      <div>
        <span className="font-medium">Daily limit reached — stop trading for today.</span>{' '}
        <span className="text-ink-2">Since the day started, {reasons.join(' and ')}.</span>
      </div>
    </div>
  )
}

function Goal({ label, value, bar }: { label: string; value: string; bar?: { value: number; max: number } }) {
  const share = bar && bar.max > 0 ? Math.max(0, Math.min(1, bar.value / bar.max)) : null
  return (
    <div>
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-xs text-muted">{label}</span>
        <span className="num text-sm font-medium">{value}</span>
      </div>
      {share !== null && (
        <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-surface-3" aria-hidden>
          <div className={clsx('h-full rounded-full', share >= 1 ? 'bg-pos' : 'bg-accent')} style={{ width: `${share * 100}%` }} />
        </div>
      )}
    </div>
  )
}

function GoalsCard({ week }: { week: Dashboard['week'] }) {
  if (week.goal_pct <= 0 && week.trade_goal <= 0 && week.min_avg_r <= 0) return null
  return (
    <Card title="This week's goals" icon={Target}>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {week.goal_pct > 0 && (
          <Goal
            label={week.goal_money === null ? `Profit target (${week.goal_pct}%)` : 'Profit target'}
            value={
              week.goal_money === null
                ? `${money(week.net_pnl)} · ${week.goal_pct}%`
                : `${money(week.net_pnl)} / ${money(week.goal_money)}`
            }
            bar={week.goal_money === null ? undefined : { value: week.net_pnl, max: week.goal_money }}
          />
        )}
        {week.trade_goal > 0 && (
          <Goal label="Trades" value={`${week.trades} / ${week.trade_goal}`} bar={{ value: week.trades, max: week.trade_goal }} />
        )}
        {week.min_avg_r > 0 && (
          <Goal
            label="Average R"
            value={`${week.avg_r === null ? '—' : `${week.avg_r >= 0 ? '+' : '−'}${Math.abs(week.avg_r).toFixed(2)}`} / ${week.min_avg_r.toFixed(2)}`}
            bar={{ value: week.avg_r ?? 0, max: week.min_avg_r }}
          />
        )}
        <Goal label="Journaling streak" value={`${week.note_streak} ${week.note_streak === 1 ? 'day' : 'days'}`} />
      </div>
      <p className="mt-3 text-[11px] text-muted">
        Week from {week.from}. Set the goals in Settings → Preferences.
      </p>
    </Card>
  )
}

function HealthBanner({ health }: { health: Dashboard['health'] }) {
  const silent = health.ea_silent_hours !== null && health.ea_silent_hours > 3
  const unnoted = health.unnoted_trades >= 5
  if (!silent && !unnoted) return null
  return (
    <div className="flex items-start gap-2 rounded-xl border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-ink">
      <AlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden />
      <div className="space-y-1">
        {silent && (
          <p>
            The EA has not reported for {Math.round(health.ea_silent_hours ?? 0)} hours, so recent trades may be missing. Check
            that MT5 is running.
          </p>
        )}
        {unnoted && (
          <p>
            {health.unnoted_trades} closed trades from the last 30 days have no journal entry.{' '}
            <Link to="/trades" className="text-accent hover:underline">
              Review them
            </Link>
            .
          </p>
        )}
      </div>
    </div>
  )
}

export function DashboardPage() {
  const { params, label } = usePeriod()
  const { params: accountParams, selected } = useAccount()
  const [view, setView] = useState<'balance' | 'pnl'>('balance')
  const { data, isLoading, error, isFetching } = useQuery({
    queryKey: ['dashboard', params, accountParams],
    queryFn: () => api.dashboard({ ...params, ...accountParams }),
    placeholderData: keepPreviousData,
  })
  const prev = data?.previous ?? null
  const s = data?.summary
  const ccy = data?.account.total?.currency ?? 'USD'
  const showBalance = view === 'balance' && !!data?.account.total
  const scoped = selected === null ? null : (data?.account.accounts.find((a) => a.id === selected) ?? null)

  return (
    <>
      <PageHeader
        title="Dashboard"
        sub={
          <span className={clsx('transition-opacity', isFetching && 'opacity-60')}>
            {label}
            {data && ` · ${data.summary.trades} closed trades · ${data.open_trades} open`}
          </span>
        }
      >
        <PeriodPicker />
      </PageHeader>
      {isLoading && <DashboardSkeleton />}
      {error && <ErrorBox error={error} />}
      {data && s && (
        <div className="space-y-4">
          <LimitsBanner today={data.today} />
          <HealthBanner health={data.health} />
          <div className="grid gap-4 lg:grid-cols-3">
            <AccountHero data={data} className="lg:col-span-2" />
            <WinLossCard data={data} />
          </div>

          {scoped && <PropPanel account={scoped} />}
          <GoalsCard week={data.week} />

          {s.trades === 0 ? (
            <Empty title="No closed trades in this range" icon={CalendarDays}>
              Pick a longer range, or check that the TradeJournalSync EA is running in MT5.
            </Empty>
          ) : (
            <>
              <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
                <Stat
                  label="Net P&L"
                  icon={TrendingUp}
                  value={<Pnl value={s.net_pnl} />}
                  delta={<Delta value={s.net_pnl} previous={prev?.net_pnl} format={money} />}
                  sub={prev ? 'vs previous' : `${money(s.gross_profit)} / ${money(s.gross_loss)}`}
                />
                <Stat
                  label="Profit factor"
                  icon={Scale}
                  value={ratio(s.profit_factor)}
                  delta={<Delta value={s.profit_factor} previous={prev?.profit_factor} format={signedRatio} />}
                  sub={`Payoff ${ratio(s.payoff_ratio)}`}
                />
                <Stat
                  label="Expectancy"
                  icon={Crosshair}
                  value={<span className={pnlClass(s.expectancy)}>{money(s.expectancy)}</span>}
                  delta={<Delta value={s.expectancy} previous={prev?.expectancy} format={money} />}
                  sub="per trade"
                />
                <Stat
                  label="Avg R"
                  icon={Layers}
                  value={<span className={pnlClass(s.avg_r)}>{rMult(s.avg_r)}</span>}
                  delta={<Delta value={s.avg_r} previous={prev?.avg_r} format={rMult} />}
                  sub={`${s.trades_with_r} of ${s.trades} with a stop`}
                />
                <Stat
                  label="Max drawdown"
                  icon={TrendingDown}
                  value={<span className="text-neg">{money(-s.max_drawdown)}</span>}
                  delta={<Delta value={s.max_drawdown} previous={prev?.max_drawdown} format={money} better="down" />}
                  sub={`Worst streak ${s.max_consecutive_losses}L`}
                />
              </div>

              <div className="grid gap-4 lg:grid-cols-3">
                <Card
                  title={showBalance ? 'Account balance' : 'Cumulative P&L'}
                  icon={LineChart}
                  className="lg:col-span-2"
                  action={
                    data.account.total && (
                      <div role="radiogroup" aria-label="Chart" className="flex rounded-lg border border-border bg-surface p-0.5 text-xs">
                        {(
                          [
                            ['balance', 'Balance'],
                            ['pnl', 'P&L'],
                          ] as const
                        ).map(([k, l]) => (
                          <button
                            key={k}
                            role="radio"
                            aria-checked={view === k}
                            onClick={() => setView(k)}
                            className={clsx('h-6 rounded-md px-2.5 font-medium', view === k ? 'bg-surface-3 text-ink' : 'text-muted hover:text-ink')}
                          >
                            {l}
                          </button>
                        ))}
                      </div>
                    )
                  }
                >
                  {showBalance ? <BalanceChart data={data.balance} ccy={ccy} /> : <EquityChart data={data.equity} height={260} />}
                </Card>
                <Card title="Net P&L by instrument" icon={Layers} action={<Link to="/instruments" className="text-xs text-accent hover:underline">Details</Link>}>
                  <BreakdownBars data={data.by_instrument} />
                </Card>
              </div>

              <div className="grid gap-4 lg:grid-cols-3">
                <Card title="Daily P&L" icon={CalendarDays} className="lg:col-span-2" action={<Link to="/calendar" className="text-xs text-accent hover:underline">Calendar</Link>}>
                  <DailyBars data={data.daily} />
                </Card>
                <Card title="By session" icon={Clock}>
                  <BreakdownBars data={data.by_session} />
                  <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
                    Avg hold: winners <span className="text-ink-2">{minutes(s.avg_hold_win_min)}</span>, losers <span className="text-ink-2">{minutes(s.avg_hold_loss_min)}</span>
                  </div>
                </Card>
              </div>

              <HeatmapCard cells={data.heatmap} />

              <div className="grid gap-4 lg:grid-cols-2">
                <Card title="R distribution" icon={Layers}>
                  <RHistogram buckets={data.r_histogram} />
                </Card>
                <Card title="Drawdown" icon={TrendingDown}>
                  <DrawdownCard stats={data.drawdown} />
                </Card>
              </div>

              <Card title="Leaving on the table" icon={Crosshair}>
                <ExcursionCard stats={data.excursions} />
              </Card>

              {prev && (
                <Card
                  title="Compared with the previous period"
                  icon={Scale}
                  action={
                    <span className="text-xs text-muted">
                      {prev.from} → {prev.to}
                    </span>
                  }
                >
                  <ComparisonCard data={data} />
                </Card>
              )}

              <div className="grid gap-4 lg:grid-cols-3">
                <Card title="What the numbers say" icon={LineChart}>
                  <ul className="-my-1 divide-y divide-border">
                    {data.insights.map((i, n) => (
                      <InsightRow key={n} insight={i} />
                    ))}
                  </ul>
                </Card>
                <Card title="Red flags" icon={Flag}>
                  <MistakeSummary data={data.mistake_cost} />
                  {data.flags.length === 0 ? (
                    <div className="text-sm text-muted">No behavioural red flags in this range.</div>
                  ) : (
                    <ul className="space-y-3.5">
                      {data.flags.map((f) => (
                        <li key={f.code + f.title}>
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-sm font-medium">{f.title}</span>
                            <SeverityBadge severity={f.severity} />
                          </div>
                          <p className="mt-0.5 text-xs leading-relaxed text-muted">{f.description}</p>
                        </li>
                      ))}
                    </ul>
                  )}
                </Card>
                <Card
                  title="Latest AI coaching"
                  icon={Sparkles}
                  action={
                    data.latest_report && (
                      <Link to={`/coach/${data.latest_report.id}`} className="inline-flex items-center gap-1 text-xs text-accent hover:underline">
                        Open <ArrowRight size={12} />
                      </Link>
                    )
                  }
                >
                  {data.latest_report ? (
                    <>
                      <div className="text-sm font-medium">{data.latest_report.title}</div>
                      <div className="text-xs text-muted">{dt(data.latest_report.created_at, 'd MMM yyyy')}</div>
                      <div className="mt-3 text-[11px] font-semibold tracking-wider text-muted uppercase">Action plan</div>
                      <ul className="mt-1.5 space-y-1.5">
                        {data.latest_report.action_plan.map((a, n) => (
                          <li key={n} className="flex gap-2 text-sm text-ink-2">
                            <CheckCircle2 size={15} className="mt-0.5 shrink-0 text-accent" aria-hidden />
                            {a}
                          </li>
                        ))}
                      </ul>
                    </>
                  ) : (
                    <div className="text-sm text-muted">
                      No reviews yet. In Claude Desktop, ask <span className="text-ink-2">“Do my weekly trading review”</span>.{' '}
                      <Link to="/coach" className="text-accent hover:underline">
                        How
                      </Link>
                    </div>
                  )}
                </Card>
              </div>
            </>
          )}
        </div>
      )}
    </>
  )
}
