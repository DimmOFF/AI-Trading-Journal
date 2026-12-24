import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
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
  Newspaper,
  RefreshCw,
  Scale,
  Sparkles,
  Target,
  TrendingDown,
  TrendingUp,
  Wallet,
  X,
} from 'lucide-react'
import { Fragment, useEffect, useRef, useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { BalanceChart, BreakdownBars, DailyBars, EquityChart, RCurveChart, Sparkline, UnderwaterChart, WinRing } from '../components/charts'
import { Card, Badge, Button, Delta, Empty, ErrorBox, InsightRow, PageHeader, PeriodPicker, Pnl, SeverityBadge, Skeleton, Stat, compactInputCls } from '../components/ui'
import { api, type Params } from '../lib/api'
import { KIND_LABELS, useAccount } from '../lib/account'
import { ago, currency, dt, minutes, money, pct, pnlClass, ratio, rMult, until } from '../lib/format'
import { flagDescription, flagTitle } from '../lib/flags'
import { useT } from '../lib/i18n'
import { usePeriod } from '../lib/period'
import { remindUnjournaled, setRemindUnjournaled } from '../lib/prefs'
import type { AccountRow, Dashboard, DrawdownStats, ExcursionGroup, ExcursionStats, HeatmapCell, HistogramBucket, MistakeCost } from '../lib/types'

const signedRatio = (d: number) => `${d > 0 ? '+' : '−'}${Math.abs(d).toFixed(2)}`

const WEEKDAY_LABELS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']

function HeatmapCard({ cells, onPick }: { cells: HeatmapCell[]; onPick?: (weekday: number, hour: number) => void }) {
  const { t } = useT()
  const max = Math.max(...cells.map((c) => Math.abs(c.net_pnl)), 1)
  const cell = (w: number, h: number) => cells.find((c) => c.weekday === w && c.hour === h)
  return (
    <Card title={t('Weekday × hour')} icon={Clock}>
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
                <span className="pr-2 text-right text-[11px] leading-5 text-muted">{t(day)}</span>
                {Array.from({ length: 24 }, (_, h) => {
                  const c = cell(w, h)
                  return (
                    <button
                      type="button"
                      key={h}
                      disabled={!c || !onPick}
                      onClick={() => c && onPick?.(w, h)}
                      aria-label={c ? t('{day} {time}, {n} trades', { day: t(day), time: `${String(h).padStart(2, '0')}:00`, n: c.trades }) : undefined}
                      className={clsx(
                        'h-5 rounded-sm',
                        c ? (c.net_pnl >= 0 ? 'bg-pos' : 'bg-neg') : 'bg-surface-3/50',
                        c && onPick && 'cursor-pointer hover:ring-1 hover:ring-white/40',
                      )}
                      style={c ? { opacity: 0.18 + 0.82 * (Math.abs(c.net_pnl) / max) } : undefined}
                      title={
                        c
                          ? t('{day} {time} · {n} trades · {pnl} · {pct} wins', {
                              day: t(day),
                              time: `${String(h).padStart(2, '0')}:00`,
                              n: c.trades,
                              pnl: money(c.net_pnl),
                              pct: pct(c.win_rate),
                            })
                          : t('{day} {time} · no trades', { day: t(day), time: `${String(h).padStart(2, '0')}:00` })
                      }
                    />
                  )
                })}
              </Fragment>
            ))}
          </div>
          <p className="mt-2 text-[11px] text-muted">
            {t('Net P&L by open hour in your display timezone. Green is profit, red is loss; darker means larger. Hover a cell for trades and win rate, click it to open those trades.')}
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
  const { t } = useT()
  const total = data.account.total
  if (!total) {
    return (
      <Card title={t('Account balance')} icon={Landmark} className={className}>
        <p className="text-sm text-muted">
          {t('Your balance appears here once the MT5 connection reports.')}{' '}
          <Link to="/settings" className="text-accent hover:underline">{t('Set it up')}</Link>
        </p>
      </Card>
    )
  }
  const ccy = total.currency
  const main = data.account.accounts.find((a) => a.currency === ccy)
  const metrics = [
    { label: t('Equity'), value: currency(total.equity, ccy), tone: undefined },
    { label: t('Open P&L'), value: money(total.floating), tone: pnlClass(total.floating) },
    { label: t('Today'), value: money(data.today.net_pnl), tone: pnlClass(data.today.net_pnl), sub: t('{n} closed', { n: data.today.trades }) },
    {
      label: t('All-time return'),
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
            <div className="text-sm font-medium text-ink-2">{t('Account balance')}</div>
            <div className="text-xs text-muted">
              {main ? `${main.broker ?? 'MT5'} · ${main.login}` : t('{n} accounts', { n: total.accounts })}
              {main?.trade_mode && ` · ${main.trade_mode}`}
              {main?.kind && ` · ${t(KIND_LABELS[main.kind])}`}
              {main?.challenge && ` · ${main.challenge}`}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-2 text-xs text-muted">
          {total.reconciled && (
            <span className="inline-flex items-center gap-1 rounded-full bg-pos/12 px-2 py-0.5 font-medium text-pos ring-1 ring-pos/20" title={t("The journal's own calculation lands exactly on the balance MT5 reports")}>
              <BadgeCheck size={13} aria-hidden /> {t('Matches MT5')}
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
            {t('Deposited {amount}', { amount: currency(total.deposits, ccy) })}
            {total.withdrawals > 0 && ` · ${t('withdrawn {amount}', { amount: currency(total.withdrawals, ccy) })}`}
          </div>
        </div>
        <div className="min-w-0 md:pl-6" aria-label={t('Balance over the selected range')}>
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
  const { t } = useT()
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
      label: t('Profit target'),
      value: Math.max(p.profit, 0),
      limit: p.target_amount,
      text: t('{used} of {limit}', { used: money(p.profit), limit: money(p.target_amount) }),
      bar: p.target_hit ? 'bg-pos' : 'bg-accent',
      flag: p.target_hit ? t('Hit') : pct(p.target_progress),
      tone: p.target_hit ? 'pos' : 'accent',
    })
  }
  if (p.dd_limit !== null) {
    bars.push({
      label: t('Max drawdown · {mode}', { mode: p.dd_mode }),
      value: Math.max(p.dd_used, 0),
      limit: p.dd_limit,
      text: t('{used} used · {left} left', { used: money(Math.max(p.dd_used, 0), { sign: false }), left: money(p.dd_remaining, { sign: false }) }),
      bar: p.dd_breached ? 'bg-neg' : 'bg-warn',
      flag: p.dd_breached ? t('Breached') : t('OK'),
      tone: p.dd_breached ? 'neg' : 'warn',
    })
  }
  if (p.daily_limit !== null) {
    bars.push({
      label: t('Daily drawdown'),
      value: Math.max(p.daily_used, 0),
      limit: p.daily_limit,
      text: t('{used} used · {left} left', { used: money(Math.max(p.daily_used, 0), { sign: false }), left: money(p.daily_remaining, { sign: false }) }),
      bar: p.daily_breached ? 'bg-neg' : 'bg-warn',
      flag: p.daily_breached ? t('Breached') : t('OK'),
      tone: p.daily_breached ? 'neg' : 'warn',
    })
  }
  if (p.consistency_limit !== null && p.consistency_limit > 0) {
    bars.push({
      label: t('Consistency'),
      value: p.consistency ?? 0,
      limit: p.consistency_limit,
      text:
        p.consistency === null
          ? t('No profit yet · max {max} from one day', { max: pct(p.consistency_limit) })
          : t('{share} from the best day · max {max}', { share: pct(p.consistency), max: pct(p.consistency_limit) }),
      bar: p.consistency_breached ? 'bg-neg' : 'bg-accent',
      flag: p.consistency === null ? '—' : p.consistency_breached ? t('Breached') : t('OK'),
      tone: p.consistency_breached ? 'neg' : 'accent',
    })
  }
  if (p.min_days !== null && p.min_days > 0) {
    bars.push({
      label: t('Trading days'),
      value: p.trading_days,
      limit: p.min_days,
      text: t('{n} of {total} days', { n: p.trading_days, total: p.min_days }),
      bar: p.min_days_met ? 'bg-pos' : 'bg-warn',
      flag: p.min_days_met ? t('Met') : t('Open'),
      tone: p.min_days_met ? 'pos' : 'warn',
    })
  }
  if (p.max_positions !== null && p.max_positions > 0) {
    bars.push({
      label: t('Open positions'),
      value: p.open_positions,
      limit: p.max_positions,
      text: t('{n} of {total} open', { n: p.open_positions, total: p.max_positions }),
      bar: p.positions_ok ? 'bg-accent' : 'bg-neg',
      flag: p.positions_ok ? t('OK') : t('Breached'),
      tone: p.positions_ok ? 'accent' : 'neg',
    })
  }
  const label = account.challenge ?? (account.kind ? KIND_LABELS[account.kind] : account.name)
  return (
    <Card title={t('Prop rules · {label}', { label })} icon={Target}>
      {bars.length === 0 ? (
        <p className="text-sm text-muted">{t('Set the initial balance and rule percentages in the account settings.')}</p>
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
      {(p.news_minutes !== null || p.weekend_violations !== null) && (
        <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted">
          {p.news_minutes !== null && (
            <span className="flex items-center gap-1.5">
              {t('News ±{n} min', { n: p.news_minutes })}
              <Badge tone={p.news_violations === null ? 'neutral' : p.news_ok ? 'pos' : 'neg'}>
                {p.news_violations === null
                  ? t('No data')
                  : p.news_violations === 0
                    ? t('OK')
                    : t(p.news_violations === 1 ? '{n} breach' : '{n} breaches', { n: p.news_violations })}
              </Badge>
            </span>
          )}
          {p.weekend_violations !== null && (
            <span className="flex items-center gap-1.5">
              {t('Weekend holds')}
              <Badge tone={p.weekend_ok ? 'pos' : 'neg'}>
                {p.weekend_violations === 0 ? t('OK') : t(p.weekend_violations === 1 ? '{n} breach' : '{n} breaches', { n: p.weekend_violations })}
              </Badge>
            </span>
          )}
        </div>
      )}
      {(p.daily_limit !== null || p.dd_limit !== null) && (
        <div className="mt-3 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
          <span>{t('If today loses')}</span>
          <input
            className={clsx(compactInputCls, 'w-14 px-2 py-1 text-xs')}
            inputMode="decimal"
            value={stress}
            onChange={(e) => setStress(e.target.value)}
            aria-label={t('Hypothetical loss today in percent')}
          />
          <span>%:</span>
          {dailyLeft !== null && (
            <span className={dailyFail ? 'text-neg' : undefined}>{t('daily')} {dailyFail ? t('breach') : t('{amount} left', { amount: money(dailyLeft, { sign: false }) })}</span>
          )}
          {ddLeft !== null && (
            <span className={ddFail ? 'text-neg' : undefined}>· {t('max drawdown')} {ddFail ? t('breach') : t('{amount} left', { amount: money(ddLeft, { sign: false }) })}</span>
          )}
        </div>
      )}
      {(p.payout !== null || p.attempt_cost !== null) && (
        <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
          {t('Payout')} {p.payout === null ? '—' : currency(p.payout, account.currency)}
          {p.attempt_cost !== null && <> · {t('fee')} {currency(p.attempt_cost, account.currency)}</>}
          {p.attempt_roi !== null && (
            <>
              {' '}
              · {t('ROI')} {p.attempt_roi > 0 ? '+' : ''}
              {pct(p.attempt_roi)}
            </>
          )}
        </div>
      )}
      <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
        {t('Balance')} {currency(p.balance, account.currency)} · {t('peak')} {currency(p.peak_balance, account.currency)} · {t('rules from')}{' '}
        {currency(p.initial_balance, account.currency)}
      </div>
      {account.attempts.length > 0 && (
        <div className="mt-3 border-t border-border pt-3 text-xs">
          <div className="mb-1 font-medium text-ink-2">{t('Past attempts')}</div>
          <ul className="space-y-0.5 text-muted">
            {account.attempts.map((a, i) => (
              <li key={i} className="flex flex-wrap justify-between gap-x-3">
                <span>
                  {t(KIND_LABELS[a.phase])} ·{' '}
                  <span className={a.result === 'passed' ? 'text-pos' : 'text-neg'}>{t(a.result)}</span>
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
  const { t } = useT()
  const navigate = useNavigate()
  const s = data.summary
  const maxLeg = Math.max(Math.abs(s.avg_win ?? 0), Math.abs(s.avg_loss ?? 0), 1)
  return (
    <Card title={t('Wins & losses')} icon={Target}>
      <div className="flex items-center gap-5">
        <WinRing summary={s} />
        <ul className="space-y-2 text-sm">
          {([
            ['Wins', s.wins, 'bg-pos', 'win'],
            ['Losses', s.losses, 'bg-neg', 'loss'],
            ['Breakeven', s.breakeven, 'bg-muted', 'breakeven'],
          ] as const).map(([label, n, dot, outcome]) => (
            <li key={label}>
              <button
                type="button"
                onClick={() => navigate(`/trades?status=closed&outcome=${outcome}`)}
                className="-mx-1 flex w-full cursor-pointer items-center gap-2 rounded px-1 hover:bg-surface-3/40"
              >
                <span className={clsx('size-2.5 rounded-full', dot)} aria-hidden />
                <span className="text-ink-2">{t(label)}</span>
                <span className="num ml-auto pl-4 font-semibold">{n}</span>
              </button>
            </li>
          ))}
          <li className="pt-1 text-xs text-muted">
            {t('Streaks: {w}W / {l}L', { w: s.max_consecutive_wins, l: s.max_consecutive_losses })}
          </li>
        </ul>
      </div>
      <div className="mt-4 space-y-2">
        {[
          ['Avg win', s.avg_win, 'bg-pos'],
          ['Avg loss', s.avg_loss, 'bg-neg'],
        ].map(([label, v, bar]) => (
          <div key={label as string} className="grid grid-cols-[4.5rem_minmax(0,1fr)_4.5rem] items-center gap-2 text-xs">
            <span className="text-muted">{t(label as string)}</span>
            <div className="h-2 rounded-full bg-surface-3" aria-hidden>
              <div className={clsx('h-full rounded-full', bar as string)} style={{ width: `${(Math.abs((v as number) ?? 0) / maxLeg) * 100}%` }} />
            </div>
            <span className="num text-right text-ink-2">{money(v as number | null)}</span>
          </div>
        ))}
        <div className="text-xs text-muted">
          {t('Payoff ratio')} <span className="num text-ink-2">{ratio(s.payoff_ratio)}</span>
          {s.payoff_ratio !== null && s.payoff_ratio > 0 && (
            <> · {t('breakeven win rate')} <span className="num text-ink-2">{pct(1 / (1 + s.payoff_ratio))}</span></>
          )}
        </div>
      </div>
    </Card>
  )
}

function MacroWindowCard({ data }: { data: Dashboard['macro'] }) {
  const { t } = useT()
  const windows = [
    ['First 10 minutes', data.first],
    ['Last 10 minutes', data.last],
  ] as const
  if (data.first.trades + data.last.trades === 0) {
    return <div className="text-sm text-muted">{t('No trades opened in the macro window in this range.')}</div>
  }
  return (
    <div>
      <table className="w-full text-sm">
        <thead>
          <tr className="text-xs text-muted">
            <th className="pb-2 text-left font-medium">{t('Window')}</th>
            <th className="pb-2 text-right font-medium">{t('Trades')}</th>
            <th className="pb-2 text-right font-medium">{t('Win rate')}</th>
            <th className="pb-2 text-right font-medium">{t('Net P&L')}</th>
            <th className="pb-2 text-right font-medium">{t('Avg R')}</th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border">
          {windows.map(([label, s]) => (
            <tr key={label}>
              <td className="py-2">{t(label)}</td>
              <td className="num py-2 text-right">{s.trades}</td>
              <td className="num py-2 text-right">{pct(s.win_rate)}</td>
              <td className={clsx('num py-2 text-right', pnlClass(s.net_pnl))}>{money(s.net_pnl)}</td>
              <td className={clsx('num py-2 text-right', pnlClass(s.avg_r))}>{rMult(s.avg_r)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="mt-2 text-[11px] text-muted">
        {t('Trades opened in the first and last 10 minutes of an hour, in your timezone.')}
      </p>
    </div>
  )
}

function RHistogram({ buckets }: { buckets: HistogramBucket[] }) {
  const { t } = useT()
  const max = Math.max(...buckets.map((b) => b.trades), 1)
  return (
    <div>
      <div className="flex items-end gap-1.5" style={{ height: 120 }}>
        {buckets.map((b, i) => (
          <div
            key={b.key}
            className="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1"
            title={t('{key}: {n} trades', { key: b.key, n: b.trades })}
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
        {t('Closed trades with a stop, by R multiple. Trades without a stop are not shown.')}
      </p>
    </div>
  )
}

function DrawdownCard({ stats }: { stats: DrawdownStats }) {
  const { t } = useT()
  const days = (v: number | null) => (v === null ? '—' : t('{n} d', { n: v.toFixed(1) }))
  return (
    <div>
      <UnderwaterChart data={stats.underwater} height={160} />
      <dl className="mt-3 grid grid-cols-3 gap-2 border-t border-border pt-3 text-xs">
        <div>
          <dt className="text-muted">{t('Max')}</dt>
          <dd className="num text-neg">{money(-stats.max_drawdown)}</dd>
        </div>
        <div>
          <dt className="text-muted">{t('Recovered in')}</dt>
          <dd className="num">{days(stats.recovery_days)}</dd>
        </div>
        <div>
          <dt className="text-muted">{t('Longest')}</dt>
          <dd className="num">{days(stats.longest_days)}</dd>
        </div>
      </dl>
      <p className="mt-2 text-[11px] text-muted">
        {t('Distance below the running peak per closed trade. "Recovered in" is the time from the peak before the deepest fall back to it.')}
      </p>
    </div>
  )
}

function MonteCarloSection({ params, defaultRuin }: { params: Params; defaultRuin: number }) {
  const { t } = useT()
  const qc = useQueryClient()
  const prefs = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const [risk, setRisk] = useState(1)
  const [draft, setDraft] = useState('1')
  const adopted = useRef(false)
  // The desktop's port changes every launch, so this choice lives in config.json.
  useEffect(() => {
    if (adopted.current || !prefs.data) return
    adopted.current = true
    const saved = prefs.data.montecarlo_risk
    if (typeof saved === 'number') {
      setRisk(saved)
      setDraft(String(saved))
    }
  }, [prefs.data])
  const { data } = useQuery({
    queryKey: ['montecarlo', params, risk, defaultRuin],
    queryFn: () => api.montecarlo({ ...params, risk, ruin: defaultRuin }),
    placeholderData: keepPreviousData,
  })
  const buckets = data?.buckets ?? []
  const max = Math.max(...buckets.map((b) => b.paths), 1)
  const commit = () => {
    const v = Math.min(10, Math.max(0.05, Number(draft) || 1))
    setRisk(v)
    setDraft(String(v))
    api
      .patchPrefs({ montecarlo_risk: v })
      .then((next) => qc.setQueryData(['prefs'], next))
      .catch(() => {})
  }
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Card title={t('R multiple over time')} icon={LineChart}>
        {data &&
          (data.r_curve.length > 0 ? (
            <RCurveChart data={data.r_curve} />
          ) : (
            <div className="text-sm text-muted">{t('No closed trades with a stop in this range.')}</div>
          ))}
        <p className="mt-2 text-[11px] text-muted">{t('Cumulative R of closed trades with a stop, in closing order.')}</p>
      </Card>
      <Card
        title={t('Monte Carlo')}
        icon={Crosshair}
        action={
          <label
            className="flex cursor-help items-center gap-1.5 text-xs text-muted"
            title={t('How much of the account each simulated trade risks. Changing it reruns the simulation right away.')}
          >
            {t('Risk per trade, %')}
            <input
              type="number"
              min="0.05"
              max="10"
              step="any"
              className="num w-16 rounded-lg border border-border bg-surface px-2 py-1 text-right text-xs text-ink outline-none focus:border-accent"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onBlur={commit}
              onKeyDown={(e) => e.key === 'Enter' && commit()}
            />
          </label>
        }
      >
        {!data ? null : !data.enough ? (
          <div className="text-sm text-muted">{t('Not enough trades with a stop to run the simulation (need at least {n}).', { n: 10 })}</div>
        ) : (
          <>
            <dl className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-4">
              <div>
                <dt
                  className="cursor-help text-muted"
                  title={t('Share of simulated runs where the drawdown from the peak reached {pct}%. Lower is safer; under 5% is usually comfortable.', { pct: data.ruin_pct })}
                >
                  {t('Chance of {pct}% drawdown', { pct: data.ruin_pct })}
                </dt>
                <dd className={clsx('num mt-1 text-lg', (data.risk_of_ruin ?? 0) > 0.05 && 'text-neg')}>{pct(data.risk_of_ruin, 1)}</dd>
              </div>
              <div>
                <dt
                  className="cursor-help text-muted"
                  title={t('Typical worst drop from the peak across the runs. Expect your real drawdown to be near this or worse.')}
                >
                  {t('Median max drawdown')}
                </dt>
                <dd className="num mt-1 text-lg">{pct((data.dd_p50 ?? 0) / 100, 1)}</dd>
              </div>
              <div>
                <dt
                  className="cursor-help text-muted"
                  title={t('A bad but possible drawdown: only 5% of the runs went deeper than this. Plan for it.')}
                >
                  {t('95th percentile drawdown')}
                </dt>
                <dd className="num mt-1 text-lg text-neg">{pct((data.dd_p95 ?? 0) / 100, 1)}</dd>
              </div>
              <div>
                <dt
                  className="cursor-help text-muted"
                  title={t('Typical account result after the simulated number of trades, in percent, at the chosen risk per trade.')}
                >
                  {t('Median result')}
                </dt>
                <dd className={clsx('num mt-1 text-lg', pnlClass(data.final_p50 ?? 0))}>{pct((data.final_p50 ?? 0) / 100, 1)}</dd>
              </div>
            </dl>
            <div className="mt-4">
              <div className="flex items-end gap-1.5" style={{ height: 100 }}>
                {buckets.map((b) => (
                  <div
                    key={b.key}
                    className="flex h-full min-w-0 flex-1 flex-col items-center justify-end gap-1"
                    title={t('{key}: {n} paths', { key: b.key, n: b.paths })}
                  >
                    <span className="num text-[10px] text-muted">{b.paths || ''}</span>
                    <div className="w-full rounded-t-sm bg-accent" style={{ height: `${(b.paths / max) * 90}%` }} />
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
            </div>
            <p className="mt-2 text-[11px] text-muted">
              {t(
                '{paths} paths over {n} trades at {risk}% risk per trade. Drawdown is measured from the running peak; a path stops at {ruin}%.',
                { paths: data.paths ?? 0, n: data.horizon ?? 0, risk: data.risk_pct, ruin: data.ruin_pct },
              )}
            </p>
          </>
        )}
      </Card>
    </div>
  )
}

function ExcursionCard({ stats }: { stats: ExcursionStats }) {
  const { t } = useT()
  const list = (title: string, groups: ExcursionGroup[]) => (
    <div>
      <div className="mb-2 text-[11px] font-semibold tracking-wider text-muted uppercase">{title}</div>
      {groups.length === 0 ? (
        <p className="text-xs text-muted">{t('Not enough trades with excursion data.')}</p>
      ) : (
        <ul className="space-y-1.5">
          {groups.map((g) => (
            <li key={g.key} className="grid grid-cols-[minmax(0,1fr)_3.5rem_4.5rem] items-center gap-2 text-xs">
              <span className="truncate text-ink-2" title={g.key}>
                {g.key}
              </span>
              <span className="num text-right">{pct(g.capture)}</span>
              <span className="num text-right text-muted">{t('{n} pts', { n: g.left_points.toFixed(0) })}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
  const metrics = [
    [t('Winners keep'), pct(stats.capture)],
    [t('Avg MFE'), stats.avg_mfe === null ? '—' : t('{n} pts', { n: stats.avg_mfe.toFixed(0) })],
    [t('Avg MAE'), stats.avg_mae === null ? '—' : t('{n} pts', { n: stats.avg_mae.toFixed(0) })],
    [t('Left on the table'), t('{n} pts', { n: stats.left_points.toFixed(0) })],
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
        {list(t('By instrument'), stats.by_instrument)}
        {list(t('By setup'), stats.by_setup)}
      </div>
      <p className="mt-3 border-t border-border pt-3 text-[11px] text-muted">
        {t('Capture is the share of the best open move that a winning trade kept. "Left on the table" sums the points a winner gave back from its peak. Points come from MT5 price excursions.')}
      </p>
    </div>
  )
}

function ComparisonCard({ data }: { data: Dashboard }) {
  const { t } = useT()
  const prev = data.previous
  if (!prev) return null
  const metrics = [
    { label: t('Net P&L'), cur: data.summary.net_pnl, old: prev.net_pnl, fmt: money },
    { label: t('Win rate'), cur: data.summary.win_rate, old: prev.win_rate, fmt: (v: number | null) => pct(v) },
    { label: t('Profit factor'), cur: data.summary.profit_factor, old: prev.profit_factor, fmt: (v: number | null) => ratio(v) },
    { label: t('Expectancy'), cur: data.summary.expectancy, old: prev.expectancy, fmt: money },
    { label: t('Avg R'), cur: data.summary.avg_r, old: prev.avg_r, fmt: rMult },
    { label: t('Trades'), cur: data.summary.trades, old: prev.trades, fmt: (v: number | null) => String(v ?? '—') },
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
              <th className="pb-2 font-medium">{t('Metric')}</th>
              <th className="pb-2 text-right font-medium">{t('This')}</th>
              <th className="pb-2 text-right font-medium">{t('Previous')}</th>
              <th className="pb-2 text-right font-medium">{t('Change')}</th>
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
        <div className="mb-2 text-[11px] font-semibold tracking-wider text-muted uppercase">{t('By setup · net P&L')}</div>
        {setups.length === 0 ? (
          <p className="text-xs text-muted">{t('No tagged setups in either period.')}</p>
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
          {t('This period · change. The previous period has the same length and ends the day before this one.')}
        </p>
      </div>
    </div>
  )
}

function MistakeSummary({ data }: { data: MistakeCost }) {
  const { t } = useT()
  if (data.trades === 0) return null
  const max = Math.max(...data.trend.map((p) => Math.abs(p.net_pnl)), 1)
  return (
    <div className="mb-3 space-y-2 border-b border-border pb-3">
      <div className="flex items-baseline justify-between gap-2 text-xs">
        <span className="text-muted">{t('{n} flagged trades', { n: data.trades })}</span>
        <span className={clsx('num font-semibold', pnlClass(data.net_pnl))}>{money(data.net_pnl)}</span>
      </div>
      <div className="flex h-10 items-end gap-1" aria-label={t('Flagged trade P&L by week')}>
        {data.trend.map((p) => (
          <div
            key={p.date}
            title={t('Week of {date}: {pnl}', { date: p.date, pnl: money(p.net_pnl) })}
            className={clsx('flex-1 rounded-t-sm', p.net_pnl >= 0 ? 'bg-pos' : 'bg-neg')}
            style={{ height: `${Math.max(6, (Math.abs(p.net_pnl) / max) * 100)}%` }}
          />
        ))}
      </div>
      <p className="text-[11px] text-muted">
        {t('Flagged trade P&L by week. A trade is counted once even when several flags name it.')}
      </p>
    </div>
  )
}

function LimitsBanner({ today }: { today: Dashboard['today'] }) {
  const { t } = useT()
  if (!today.trade_limit_hit && !today.loss_limit_hit) return null
  const reasons = [
    today.loss_limit_hit && t('today is {pnl}, your loss limit is {limit}', { pnl: money(today.net_pnl), limit: money(today.limit_loss ?? 0) }),
    today.trade_limit_hit && t('you have closed {n} of {limit} trades today', { n: today.trades, limit: today.limit_trades }),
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
        <span className="font-medium">{t('Daily limit reached — stop trading for today.')}</span>{' '}
        <span className="text-ink-2">{t('Since the day started, {reasons}.', { reasons: reasons.join(` ${t('and')} `) })}</span>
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
  const { t } = useT()
  if (week.goal_pct <= 0 && week.trade_goal <= 0 && week.min_avg_r <= 0) return null
  return (
    <Card title={t("This week's goals")} icon={Target}>
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {week.goal_pct > 0 && (
          <Goal
            label={week.goal_money === null ? t('Profit target ({pct}%)', { pct: week.goal_pct }) : t('Profit target')}
            value={
              week.goal_money === null
                ? `${money(week.net_pnl)} · ${week.goal_pct}%`
                : `${money(week.net_pnl)} / ${money(week.goal_money)}`
            }
            bar={week.goal_money === null ? undefined : { value: week.net_pnl, max: week.goal_money }}
          />
        )}
        {week.trade_goal > 0 && (
          <Goal label={t('Trades')} value={`${week.trades} / ${week.trade_goal}`} bar={{ value: week.trades, max: week.trade_goal }} />
        )}
        {week.min_avg_r > 0 && (
          <Goal
            label={t('Average R')}
            value={`${week.avg_r === null ? '—' : `${week.avg_r >= 0 ? '+' : '−'}${Math.abs(week.avg_r).toFixed(2)}`} / ${week.min_avg_r.toFixed(2)}`}
            bar={{ value: week.avg_r ?? 0, max: week.min_avg_r }}
          />
        )}
        <Goal label={t('Journaling streak')} value={t(week.note_streak === 1 ? '{n} day' : '{n} days', { n: week.note_streak })} />
      </div>
      <p className="mt-3 text-[11px] text-muted">
        {t('Week from {from}. Set the goals in Settings → General.', { from: week.from })}
      </p>
    </Card>
  )
}

function HealthBanner({ health }: { health: Dashboard['health'] }) {
  const { t } = useT()
  const [remind, setRemind] = useState(remindUnjournaled)
  const silent = health.ea_silent_hours !== null && health.ea_silent_hours > 3
  const unnoted = remind && health.unnoted_trades >= 5
  if (!silent && !unnoted) return null
  return (
    <div className="flex items-start gap-2 rounded-xl border border-warn/30 bg-warn/10 px-3 py-2 text-sm text-ink">
      <AlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden />
      <div className="space-y-1">
        {silent && (
          <p>
            {t('MT5 has not reported for {n} hours, so recent trades may be missing. Check that MT5 is running.', { n: Math.round(health.ea_silent_hours ?? 0) })}
          </p>
        )}
        {unnoted && (
          <p className="flex items-start gap-2">
            <span>
              {t('{n} closed trades from the last 30 days have no journal entry.', { n: health.unnoted_trades })}{' '}
              <Link to="/trades" className="text-accent hover:underline">
                {t('Review them')}
              </Link>
              .
            </span>
            <button
              onClick={() => {
                setRemindUnjournaled(false)
                setRemind(false)
              }}
              title={t('Hide this reminder (Settings → General)')}
              aria-label={t('Hide the journal reminder')}
              className="ml-auto shrink-0 rounded p-0.5 text-muted transition-colors hover:text-ink"
            >
              <X size={14} />
            </button>
          </p>
        )}
      </div>
    </div>
  )
}

function NewsCard() {
  const { t } = useT()
  const qc = useQueryClient()
  const { data, isLoading } = useQuery({ queryKey: ['news'], queryFn: api.news })
  // The News tab's currency filter also narrows this card.
  const prefs = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const legacy = prefs.data?.news_currency
  const currencies = prefs.data?.news_currencies ?? (legacy && legacy !== 'all' ? [legacy] : [])
  // The countdown and the recent-events window follow the clock.
  const [nowMs, setNowMs] = useState(() => Date.now())
  useEffect(() => {
    const id = setInterval(() => setNowMs(Date.now()), 30_000)
    return () => clearInterval(id)
  }, [])
  const refresh = useMutation({
    mutationFn: api.refreshNews,
    onSuccess: (feed) => {
      qc.setQueryData(['news'], feed)
      qc.invalidateQueries({ queryKey: ['dashboard'] })
    },
  })
  const events = (data?.events ?? []).filter(
    (event) =>
      event.impact === 'High' &&
      new Date(event.time).getTime() >= nowMs - 3_600_000 &&
      (currencies.length === 0 || currencies.includes(event.country)),
  )
  // The soonest upcoming timestamp goes into its own list; the rest follow
  // without repeating those events below.
  const upcoming = events.filter((event) => Date.parse(event.time) > nowMs)
  const nextAt = upcoming.length > 0 ? Math.min(...upcoming.map((event) => Date.parse(event.time))) : null
  const nextEvents = nextAt === null ? [] : events.filter((event) => Date.parse(event.time) === nextAt)
  const nextIds = new Set(nextEvents.map((event) => event.id))
  const rest = events.filter((event) => !nextIds.has(event.id)).slice(0, Math.max(0, 8 - nextEvents.length))
  const error = refresh.error ?? (data?.error ? new Error(data.error) : null)
  return (
    <Card
      title={t('Economic calendar')}
      icon={Newspaper}
      action={
        <Link to="/news" className="text-xs text-accent hover:underline">
          {t('All news')}
        </Link>
      }
    >
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
        <span>
          {t('High-impact events · next 7 days · updated {ago}', { ago: ago(data?.updated_at) })}
          {currencies.length > 0 && ` · ${currencies.join(', ')}`}
        </span>
        <Button size="sm" variant="ghost" disabled={refresh.isPending} onClick={() => refresh.mutate()}>
          <RefreshCw size={13} className={clsx(refresh.isPending && 'animate-spin')} /> {t('Refresh')}
        </Button>
      </div>
      {error && <ErrorBox error={error} />}
      {events.length === 0 ? (
        <p className="mt-2 text-sm text-muted">{isLoading ? t('Loading…') : t('No high-impact events in the next week.')}</p>
      ) : (
        <>
          {nextEvents.length > 0 && (
            <div className="mt-2 divide-y divide-border rounded-xl border border-border bg-surface/60 text-sm">
              {nextEvents.map((event, i) => (
                <div key={event.id} className="flex items-center gap-2 px-3 py-2">
                  <span className="w-12 shrink-0 text-[10px] font-semibold tracking-wider text-muted uppercase">
                    {i === 0 ? t('Next') : ''}
                  </span>
                  <Badge tone="neg">{t(event.impact)}</Badge>
                  <span className="num text-xs text-muted">{dt(event.time, 'HH:mm')}</span>
                  <span className="text-xs font-semibold">{event.country}</span>
                  <span className="min-w-0 flex-1 truncate">{event.title}</span>
                  <span className="num shrink-0 text-sm font-semibold text-accent">
                    {until(Date.parse(event.time) - nowMs, t)}
                  </span>
                </div>
              ))}
            </div>
          )}
          {rest.length > 0 && (
            <ul className="mt-2 divide-y divide-border text-sm">
              {rest.map((event) => (
                <li key={event.id} className="flex items-center gap-3 py-1.5">
                  <span className="w-16 shrink-0 text-xs text-muted">{dt(event.time, 'EEE d MMM')}</span>
                  <span className="w-10 shrink-0 text-xs font-semibold">{event.country}</span>
                  <span className="min-w-0 flex-1 truncate">{event.title}</span>
                  <span className="text-xs text-muted">{dt(event.time, 'HH:mm')}</span>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </Card>
  )
}

export function DashboardPage() {
  const { t } = useT()
  const { params, label } = usePeriod()
  const { params: accountParams, selected } = useAccount()
  const navigate = useNavigate()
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

  // Every dashboard link keeps the closed-trade scope the cards are computed from.
  const toTrades = (query = '') => navigate(`/trades?status=closed${query ? `&${query}` : ''}`)
  const openDay = (date: string) => toTrades(`from=${date}&to=${date}`)

  return (
    <>
      <PageHeader
        title={t('Dashboard')}
        sub={
          <span className={clsx('transition-opacity', isFetching && 'opacity-60')}>
            {label}
            {data && ` · ${t('{n} closed trades · {open} open', { n: data.summary.trades, open: data.open_trades })}`}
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

          {s.trades > 0 && (
            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
              <Stat
                label={t('Net P&L')}
                icon={TrendingUp}
                value={<Pnl value={s.net_pnl} />}
                delta={<Delta value={s.net_pnl} previous={prev?.net_pnl} format={money} />}
                sub={prev ? t('vs previous') : `${money(s.gross_profit)} / ${money(s.gross_loss)}`}
              />
              <Stat
                label={t('Profit factor')}
                icon={Scale}
                value={ratio(s.profit_factor)}
                delta={<Delta value={s.profit_factor} previous={prev?.profit_factor} format={signedRatio} />}
                sub={t('Payoff {value}', { value: ratio(s.payoff_ratio) })}
              />
              <Stat
                label={t('Expectancy')}
                icon={Crosshair}
                value={<span className={pnlClass(s.expectancy)}>{money(s.expectancy)}</span>}
                delta={<Delta value={s.expectancy} previous={prev?.expectancy} format={money} />}
                sub={t('per trade')}
              />
              <Stat
                label={t('Avg R')}
                icon={Layers}
                value={<span className={pnlClass(s.avg_r)}>{rMult(s.avg_r)}</span>}
                delta={<Delta value={s.avg_r} previous={prev?.avg_r} format={rMult} />}
                sub={t('{n} of {total} with a stop', { n: s.trades_with_r, total: s.trades })}
              />
              <Stat
                label={t('Max drawdown')}
                icon={TrendingDown}
                value={<span className="text-neg">{money(-s.max_drawdown)}</span>}
                delta={<Delta value={s.max_drawdown} previous={prev?.max_drawdown} format={money} better="down" />}
                sub={t('Worst streak {n}L', { n: s.max_consecutive_losses })}
              />
            </div>
          )}

          {scoped && <PropPanel account={scoped} />}
          <NewsCard />
          <GoalsCard week={data.week} />

          {s.trades === 0 ? (
            <Empty title={t('No closed trades in this range')} icon={CalendarDays}>
              {t('Pick a longer range, or check that MT5 sync is running.')}
            </Empty>
          ) : (
            <>
              <div className="grid gap-4 lg:grid-cols-3">
                <Card
                  title={t(showBalance ? 'Account balance' : 'Cumulative P&L')}
                  icon={LineChart}
                  className="lg:col-span-2"
                  action={
                    data.account.total && (
                      <div role="radiogroup" aria-label={t('Chart')} className="flex rounded-lg border border-border bg-surface p-0.5 text-xs">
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
                            {t(l)}
                          </button>
                        ))}
                      </div>
                    )
                  }
                >
                  {showBalance ? <BalanceChart data={data.balance} ccy={ccy} /> : <EquityChart data={data.equity} height={260} />}
                </Card>
                <Card title={t('Net P&L by instrument')} icon={Layers} action={<Link to="/instruments" className="text-xs text-accent hover:underline">{t('Details')}</Link>}>
                  <BreakdownBars data={data.by_instrument} onPick={(key) => toTrades(`instrument=${encodeURIComponent(key)}`)} />
                </Card>
              </div>

              <div className="grid gap-4 lg:grid-cols-3">
                <Card title={t('Daily P&L')} icon={CalendarDays} className="lg:col-span-2" action={<Link to="/calendar" className="text-xs text-accent hover:underline">{t('Calendar')}</Link>}>
                  <DailyBars data={data.daily} onPick={openDay} />
                  <p className="mt-2 text-[11px] text-muted">{t("Click a bar to open that day's trades.")}</p>
                </Card>
                <Card title={t('By session')} icon={Clock}>
                  <BreakdownBars
                    data={data.by_session}
                    onPick={(key) => toTrades(key === 'unknown' ? '' : `session=${encodeURIComponent(key)}`)}
                  />
                  <div className="mt-3 border-t border-border pt-3 text-xs text-muted">
                    {t('Avg hold: winners')} <span className="text-ink-2">{minutes(s.avg_hold_win_min)}</span>, {t('losers')} <span className="text-ink-2">{minutes(s.avg_hold_loss_min)}</span>
                  </div>
                </Card>
              </div>

              <HeatmapCard cells={data.heatmap} onPick={(w, h) => toTrades(`weekday=${w}&hour=${h}`)} />

              <Card title={t('Macro Window')} icon={Clock}>
                <MacroWindowCard data={data.macro} />
              </Card>

              <div className="grid gap-4 lg:grid-cols-2">
                <Card title={t('R distribution')} icon={Layers}>
                  <RHistogram buckets={data.r_histogram} />
                </Card>
                <Card title={t('Drawdown')} icon={TrendingDown}>
                  <DrawdownCard stats={data.drawdown} />
                </Card>
              </div>

              <MonteCarloSection params={{ ...params, ...accountParams }} defaultRuin={scoped?.max_dd_pct ?? 20} />

              <Card title={t('Leaving on the table')} icon={Crosshair}>
                <ExcursionCard stats={data.excursions} />
              </Card>

              {prev && (
                <Card
                  title={t('Compared with the previous period')}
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
                <Card title={t('What the numbers say')} icon={LineChart}>
                  <ul className="-my-1 divide-y divide-border">
                    {data.insights.map((i, n) => (
                      <InsightRow key={n} insight={i} />
                    ))}
                  </ul>
                </Card>
                <Card title={t('Red flags')} icon={Flag}>
                  <MistakeSummary data={data.mistake_cost} />
                  {data.flags.length === 0 ? (
                    <div className="text-sm text-muted">{t('No behavioural red flags in this range.')}</div>
                  ) : (
                    <ul className="space-y-3.5">
                      {data.flags.map((f) => (
                        <li key={f.code + f.title}>
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-sm font-medium">{flagTitle(f)}</span>
                            <SeverityBadge severity={f.severity} />
                          </div>
                          <p className="mt-0.5 text-xs leading-relaxed text-muted">{flagDescription(f)}</p>
                        </li>
                      ))}
                    </ul>
                  )}
                </Card>
                <Card
                  title={t('Latest AI coaching')}
                  icon={Sparkles}
                  action={
                    data.latest_report && (
                      <Link to={`/coach/${data.latest_report.id}`} className="inline-flex items-center gap-1 text-xs text-accent hover:underline">
                        {t('Open')} <ArrowRight size={12} />
                      </Link>
                    )
                  }
                >
                  {data.latest_report ? (
                    <>
                      <div className="text-sm font-medium">{data.latest_report.title}</div>
                      <div className="text-xs text-muted">{dt(data.latest_report.created_at, 'd MMM yyyy')}</div>
                      <div className="mt-3 text-[11px] font-semibold tracking-wider text-muted uppercase">{t('Action plan')}</div>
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
                      {t('No reviews yet. In Claude Desktop, ask')}{' '}
                      <span className="text-ink-2">“{t('Do my weekly trading review')}”</span>.{' '}
                      <Link to="/coach" className="text-accent hover:underline">
                        {t('How')}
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
