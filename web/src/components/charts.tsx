import { useEffect, useRef, useState, type ReactNode } from 'react'
import {
  Area,
  AreaChart,
  Bar,
  BarChart,
  CartesianGrid,
  Cell,
  Line,
  LineChart,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts'
import { abbr, compactMoney, currency, dt, money, pct, rMult } from '../lib/format'
import { useT } from '../lib/i18n'
import { tradeZone } from '../lib/tradeZone'
import type { BalancePoint, CandleSeries, DailyPoint, Direction, EquityPoint, Group, RPoint, Summary, UnderwaterPoint } from '../lib/types'

const C = {
  accent: '#3987e5',
  pos: '#0ca30c',
  neg: '#e66767',
  grid: '#2c2c2a',
  baseline: '#383835',
  muted: '#898781',
  ink2: '#c3c2b7',
  page: '#0d0d0d',
}

const axis = { stroke: C.baseline, tick: { fill: C.muted, fontSize: 11 }, tickLine: false }

const DAY = 86_400_000

/** A real time axis: ticks at local midnights (or every few hours for short ranges). */
function timeAxis(times: number[]) {
  const lo = Math.min(...times)
  const hi = Math.max(...times)
  const span = hi - lo
  if (span <= 2 * DAY) {
    const step = span <= DAY / 2 ? 3_600_000 * 2 : 3_600_000 * 6
    const ticks = []
    for (let t = Math.ceil(lo / step) * step; t <= hi; t += step) ticks.push(t)
    return { ticks, fmt: (v: number) => dt(new Date(v).toISOString(), 'HH:mm') }
  }
  const stepDays = Math.max(1, Math.ceil(span / DAY / 8))
  const first = new Date(lo)
  first.setHours(0, 0, 0, 0)
  const ticks = []
  for (let d = new Date(first); d.getTime() <= hi; d.setDate(d.getDate() + stepDays)) {
    if (d.getTime() >= lo) ticks.push(d.getTime())
  }
  return { ticks, fmt: (v: number) => dt(new Date(v).toISOString(), span > 300 * DAY ? 'MMM yy' : 'd MMM') }
}

function TipBox({ title, children }: { title: ReactNode; children: ReactNode }) {
  return (
    <div className="rounded-lg border border-border bg-surface-2 px-3 py-2 text-xs shadow-xl">
      <div className="mb-1 font-medium text-ink">{title}</div>
      <div className="space-y-0.5 text-ink-2">{children}</div>
    </div>
  )
}

function Row({ label, value, tone }: { label: string; value: ReactNode; tone?: number }) {
  const cls = tone === undefined || tone === 0 ? 'text-ink' : tone > 0 ? 'text-pos' : 'text-neg'
  return (
    <div className="flex justify-between gap-4">
      <span className="text-muted">{label}</span>
      <span className={`num ${cls}`}>{value}</span>
    </div>
  )
}

export function EquityChart({ data, height = 240 }: { data: EquityPoint[]; height?: number }) {
  const { t: tr } = useT()
  const points = (data.length ? [{ time: data[0].time, equity: 0, pnl: 0, trade_id: 0 }, ...data] : []).map((p) => ({ ...p, t: Date.parse(p.time) }))
  const { ticks, fmt } = timeAxis(points.length ? points.map((p) => p.t) : [Date.now()])
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={points} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
        <defs>
          <linearGradient id="eq" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={C.accent} stopOpacity={0.25} />
            <stop offset="100%" stopColor={C.accent} stopOpacity={0} />
          </linearGradient>
        </defs>
        <CartesianGrid stroke={C.grid} vertical={false} />
        <XAxis dataKey="t" type="number" scale="time" domain={['dataMin', 'dataMax']} ticks={ticks} tickFormatter={fmt} {...axis} />
        <YAxis {...axis} axisLine={false} width={52} tickFormatter={(v: number) => compactMoney(v)} />
        <ReferenceLine y={0} stroke={C.baseline} />
        <Tooltip
          cursor={{ stroke: C.muted, strokeDasharray: '3 3' }}
          content={({ active, payload }) => {
            const p = active && payload?.[0]?.payload
            if (!p || !p.trade_id) return null
            return (
              <TipBox title={dt(p.time, 'd MMM yyyy HH:mm')}>
                <Row label={tr('Equity')} value={money(p.equity)} tone={p.equity} />
                <Row label={tr('Trade')} value={money(p.pnl)} tone={p.pnl} />
              </TipBox>
            )
          }}
        />
        <Area type="stepAfter" dataKey="equity" baseValue={0} stroke={C.accent} strokeWidth={2} fill="url(#eq)" activeDot={{ r: 4, stroke: '#1a1a19', strokeWidth: 2 }} isAnimationActive={false} />
      </AreaChart>
    </ResponsiveContainer>
  )
}

export function RCurveChart({ data, height = 220 }: { data: RPoint[]; height?: number }) {
  const { t: tr } = useT()
  const points = (data.length ? [{ time: data[0].time, r: 0, total_r: 0, trade_id: 0 }, ...data] : []).map((p) => ({
    ...p,
    t: Date.parse(p.time),
  }))
  const { ticks, fmt } = timeAxis(points.length ? points.map((p) => p.t) : [Date.now()])
  return (
    <ResponsiveContainer width="100%" height={height}>
      <LineChart data={points} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
        <CartesianGrid stroke={C.grid} vertical={false} />
        <XAxis dataKey="t" type="number" scale="time" domain={['dataMin', 'dataMax']} ticks={ticks} tickFormatter={fmt} {...axis} />
        <YAxis {...axis} axisLine={false} width={46} tickFormatter={(v: number) => `${v}R`} />
        <ReferenceLine y={0} stroke={C.baseline} />
        <Tooltip
          cursor={{ stroke: C.muted, strokeDasharray: '3 3' }}
          content={({ active, payload }) => {
            const p = active && payload?.[0]?.payload
            if (!p || !p.trade_id) return null
            return (
              <TipBox title={dt(p.time, 'd MMM yyyy HH:mm')}>
                <Row label={tr('Trade')} value={rMult(p.r)} tone={p.r} />
                <Row label={tr('Cumulative R')} value={rMult(p.total_r)} tone={p.total_r} />
              </TipBox>
            )
          }}
        />
        <Line type="stepAfter" dataKey="total_r" stroke={C.accent} strokeWidth={2} dot={false} isAnimationActive={false} />
      </LineChart>
    </ResponsiveContainer>
  )
}

export function DailyBars({ data, height = 200, onPick }: { data: DailyPoint[]; height?: number; onPick?: (date: string) => void }) {
  const { t: tr } = useT()
  return (
    <ResponsiveContainer width="100%" height={height}>
      <BarChart data={data} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
        <CartesianGrid stroke={C.grid} vertical={false} />
        <XAxis dataKey="date" {...axis} tickFormatter={(v: string) => dt(v, 'd MMM')} minTickGap={32} />
        <YAxis {...axis} axisLine={false} width={52} tickFormatter={(v: number) => compactMoney(v)} />
        <ReferenceLine y={0} stroke={C.baseline} />
        <Tooltip
          cursor={{ fill: 'rgba(255,255,255,0.04)' }}
          content={({ active, payload }) => {
            const p = active && (payload?.[0]?.payload as DailyPoint | undefined)
            if (!p) return null
            return (
              <TipBox title={dt(p.date, 'EEE d MMM yyyy')}>
                <Row label={tr('Net')} value={money(p.net_pnl)} tone={p.net_pnl} />
                <Row label={tr('Trades')} value={tr('{n} ({wins}W / {losses}L)', { n: p.trades, wins: p.wins, losses: p.losses })} />
              </TipBox>
            )
          }}
        />
        <Bar
          dataKey="net_pnl"
          radius={[4, 4, 0, 0]}
          maxBarSize={18}
          isAnimationActive={false}
          className={onPick ? 'cursor-pointer' : undefined}
          onClick={(d) => {
            const p = (d as { payload?: DailyPoint }).payload
            if (p) onPick?.(p.date)
          }}
        >
          {data.map((d) => (
            <Cell key={d.date} fill={d.net_pnl >= 0 ? C.pos : C.neg} />
          ))}
        </Bar>
      </BarChart>
    </ResponsiveContainer>
  )
}

/** How far below the running peak the account was, per closed trade. */
export function UnderwaterChart({ data, height = 180 }: { data: UnderwaterPoint[]; height?: number }) {
  const { t: tr } = useT()
  if (data.length === 0) return <div className="grid h-40 place-items-center text-sm text-muted">{tr('No closed trades in this range.')}</div>
  const points = data.map((p) => ({ ...p, t: Date.parse(p.time), dd: -p.drawdown }))
  const { ticks, fmt } = timeAxis(points.map((p) => p.t))
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={points} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
        <CartesianGrid stroke={C.grid} vertical={false} />
        <XAxis dataKey="t" type="number" scale="time" domain={['dataMin', 'dataMax']} ticks={ticks} tickFormatter={fmt} {...axis} />
        <YAxis {...axis} axisLine={false} width={52} tickFormatter={(v: number) => compactMoney(v)} />
        <ReferenceLine y={0} stroke={C.baseline} />
        <Tooltip
          cursor={{ stroke: C.muted, strokeDasharray: '3 3' }}
          content={({ active, payload }) => {
            const p = active && (payload?.[0]?.payload as (UnderwaterPoint & { t: number }) | undefined)
            if (!p) return null
            return (
              <TipBox title={dt(p.time, 'd MMM yyyy HH:mm')}>
                <Row label={tr('Below peak')} value={money(p.drawdown)} tone={p.drawdown > 0 ? -1 : 0} />
              </TipBox>
            )
          }}
        />
        <Area type="stepAfter" dataKey="dd" baseValue={0} stroke={C.neg} strokeWidth={2} fill={C.neg} fillOpacity={0.2} isAnimationActive={false} />
      </AreaChart>
    </ResponsiveContainer>
  )
}

/** Diverging net P&L bars per group (instrument, session, weekday…); every row is labelled, so no hover is needed. */
export function BreakdownBars({ data, sortByValue = false, onPick }: { data: Group[]; sortByValue?: boolean; onPick?: (key: string) => void }) {
  const { t: tr } = useT()
  const rows = sortByValue ? [...data].sort((a, b) => b.net_pnl - a.net_pnl) : data
  const max = Math.max(...rows.map((g) => Math.abs(g.net_pnl)), 1)
  return (
    <ul className="space-y-2.5" aria-label={tr('Net P&L by group')}>
      {rows.map((g) => {
        const w = (Math.abs(g.net_pnl) / max) * 50
        return (
          <li key={g.key}>
            <button
              type="button"
              disabled={!onPick}
              onClick={() => onPick?.(g.key)}
              className={`grid w-full grid-cols-[minmax(0,9.5rem)_minmax(0,1fr)_4.5rem] items-center gap-3 rounded-md text-left ${onPick ? 'cursor-pointer hover:bg-surface-3/40' : ''}`}
            >
              <div className="min-w-0">
                <div className="truncate text-sm text-ink">{tr(g.key)}</div>
                <div className="num truncate text-[11px] text-muted">
                  {tr('{n} trades', { n: g.trades })} · {pct(g.win_rate)} · {rMult(g.avg_r)}
                </div>
              </div>
              <div className="relative h-2.5" aria-hidden>
                <div className="absolute inset-y-[-4px] left-1/2 w-px bg-baseline" />
                <div
                  className="absolute inset-y-0"
                  style={{
                    ...(g.net_pnl >= 0 ? { left: '50%', borderRadius: '0 4px 4px 0' } : { right: '50%', borderRadius: '4px 0 0 4px' }),
                    width: `${w}%`,
                    background: g.net_pnl >= 0 ? C.pos : C.neg,
                  }}
                />
              </div>
              <div className="num text-right text-sm text-ink-2">{compactMoney(g.net_pnl)}</div>
            </button>
          </li>
        )
      })}
    </ul>
  )
}

/** MFE/MAE strip for one trade: worst point, best point and where it closed, in points. */export function ExcursionBar({ mae, mfe, result }: { mae: number; mfe: number; result: number }) {
  const { t: tr } = useT()
  const span = Math.max(mae + mfe, 1)
  const zero = (mae / span) * 100
  const at = ((mae + result) / span) * 100
  const kept = mfe > 0 && result > 0 ? result / mfe : null
  return (
    <div>
      <div
        className="relative h-3 rounded-full bg-surface-3"
        role="img"
        aria-label={tr('Max adverse {mae} points, max favourable {mfe} points, closed at {result} points', {
          mae: mae.toFixed(0),
          mfe: mfe.toFixed(0),
          result: result.toFixed(0),
        })}
      >
        <div className="absolute inset-y-0 left-0 rounded-l-full bg-neg/50" style={{ width: `${zero}%` }} />
        <div className="absolute inset-y-0 rounded-r-full bg-pos/50" style={{ left: `${zero}%`, right: 0 }} />
        <div className="absolute -inset-y-1 w-0.5 bg-ink-2" style={{ left: `${zero}%` }} />
        <div className="absolute -top-1.5 h-6 w-1.5 -translate-x-1/2 rounded-full border-2 border-surface bg-ink" style={{ left: `${Math.min(Math.max(at, 0), 100)}%` }} />
      </div>
      <div className="mt-2 flex justify-between text-xs text-muted">
        <span className="num">{tr('MAE −{n} pts', { n: mae.toFixed(0) })}</span>
        <span className="num text-ink-2">
          {tr('Closed {sign}{points} pts', { sign: result >= 0 ? '+' : '−', points: Math.abs(result).toFixed(0) })}
          {kept !== null && tr(' · kept {pct}% of the best', { pct: (kept * 100).toFixed(0) })}
        </span>
        <span className="num">{tr('MFE +{n} pts', { n: mfe.toFixed(0) })}</span>
      </div>
    </div>
  )
}

function balanceDomain(data: BalancePoint[]): [number, number] {
  const values = data.map((d) => d.balance)
  const lo = Math.min(...values)
  const hi = Math.max(...values)
  const pad = Math.max((hi - lo) * 0.12, Math.abs(hi) * 0.002, 1)
  return [lo - pad, hi + pad]
}

/** Account balance over time. Drawn as steps: the balance only changes when a deal books. */
export function BalanceChart({ data, ccy, height = 260 }: { data: BalancePoint[]; ccy: string; height?: number }) {
  const { t: tr } = useT()
  if (data.length === 0) return <div className="grid h-40 place-items-center text-sm text-muted">{tr('No balance changes in this range.')}</div>
  const opening = data[0].balance
  const points = data.map((p) => ({ ...p, t: Date.parse(p.time) }))
  const { ticks, fmt } = timeAxis(points.map((p) => p.t))
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={points} margin={{ top: 8, right: 8, bottom: 0, left: 0 }}>
        <defs>
          <linearGradient id="bal" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={C.accent} stopOpacity={0.28} />
            <stop offset="100%" stopColor={C.accent} stopOpacity={0} />
          </linearGradient>
        </defs>
        <CartesianGrid stroke={C.grid} vertical={false} />
        <XAxis dataKey="t" type="number" scale="time" domain={['dataMin', 'dataMax']} ticks={ticks} tickFormatter={fmt} {...axis} />
        <YAxis {...axis} axisLine={false} width={52} domain={balanceDomain(data)} tickFormatter={abbr} />
        <ReferenceLine y={opening} stroke={C.muted} strokeDasharray="4 4" />
        <Tooltip
          cursor={{ stroke: C.muted, strokeDasharray: '3 3' }}
          content={({ active, payload }) => {
            const p = active && (payload?.[0]?.payload as BalancePoint | undefined)
            if (!p) return null
            return (
              <TipBox title={dt(p.time, 'd MMM yyyy HH:mm')}>
                <Row label={tr('Balance')} value={currency(p.balance, ccy)} />
                {p.kind !== 'open' && <Row label={p.kind === 'cash' ? tr('Deposit / withdrawal') : tr('Deal')} value={money(p.change)} tone={p.change} />}
                <Row label={tr('Since start')} value={money(p.balance - opening)} tone={p.balance - opening} />
              </TipBox>
            )
          }}
        />
        <Area type="stepAfter" dataKey="balance" baseValue="dataMin" stroke={C.accent} strokeWidth={2} fill="url(#bal)" activeDot={{ r: 4, stroke: '#1a1a19', strokeWidth: 2 }} isAnimationActive={false} />
      </AreaChart>
    </ResponsiveContainer>
  )
}

/** Tiny balance line for the account card; no axes, the card states the numbers. */
export function Sparkline({ data, height = 56 }: { data: BalancePoint[]; height?: number }) {
  if (data.length < 2) return null
  return (
    <ResponsiveContainer width="100%" height={height}>
      <AreaChart data={data} margin={{ top: 4, right: 0, bottom: 0, left: 0 }}>
        <defs>
          <linearGradient id="spark" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor={C.accent} stopOpacity={0.35} />
            <stop offset="100%" stopColor={C.accent} stopOpacity={0} />
          </linearGradient>
        </defs>
        <YAxis hide domain={balanceDomain(data)} />
        <Area type="stepAfter" dataKey="balance" baseValue="dataMin" stroke={C.accent} strokeWidth={2} fill="url(#spark)" dot={false} isAnimationActive={false} />
      </AreaChart>
    </ResponsiveContainer>
  )
}

/** Wins / losses / breakeven as a ring with the win rate in the middle; counts are labelled beside it. */
export function WinRing({ summary, size = 132 }: { summary: Summary; size?: number }) {
  const { t: tr } = useT()
  const parts = [
    { n: summary.wins, color: C.pos },
    { n: summary.losses, color: C.neg },
    { n: summary.breakeven, color: C.muted },
  ].filter((p) => p.n > 0)
  const total = parts.reduce((s, p) => s + p.n, 0)
  const stroke = 12
  const r = (size - stroke) / 2
  const circ = 2 * Math.PI * r
  const gap = parts.length > 1 ? 3 : 0
  let offset = 0
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      role="img"
      aria-label={tr('Win rate {rate}: {wins} wins, {losses} losses, {breakeven} breakeven', {
        rate: pct(summary.win_rate),
        wins: summary.wins,
        losses: summary.losses,
        breakeven: summary.breakeven,
      })}
    >
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke={C.grid} strokeWidth={stroke} />
      {total > 0 &&
        parts.map((p, i) => {
          const len = (p.n / total) * circ
          const el = (
            <circle
              key={i}
              cx={size / 2}
              cy={size / 2}
              r={r}
              fill="none"
              stroke={p.color}
              strokeWidth={stroke}
              strokeLinecap="butt"
              strokeDasharray={`${Math.max(len - gap, 0)} ${circ}`}
              strokeDashoffset={-offset}
              transform={`rotate(-90 ${size / 2} ${size / 2})`}
            />
          )
          offset += len
          return el
        })}
      <text x="50%" y="47%" textAnchor="middle" fill="#f0efec" fontSize={24} fontWeight={600}>
        {pct(summary.win_rate)}
      </text>
      <text x="50%" y="62%" textAnchor="middle" fill={C.muted} fontSize={11}>
        {tr('win rate')}
      </text>
    </svg>
  )
}


/** The slice of price action around one trade, with the entry and exit marked. */
export function CandleChart({
  data,
  entry,
  exit,
  openTime,
  closeTime,
  win,
  position = null,
  plan = null,
  tall = false,
  details = false,
  plannedTp = true,
}: {
  data: CandleSeries
  entry: number
  exit: number | null
  openTime: string
  closeTime: string | null
  win: boolean
  /** The plan as a TradingView-style long/short box: entry to stop and target. */
  position?: { direction: Direction; sl: number; tp: number | null } | null
  /** The plan for the tooltip; independent of whether the boxes are drawn. */
  plan?: { direction: Direction; sl: number; tp: number | null } | null
  /** Fill the window height instead of the 240 px strip. */
  tall?: boolean
  /** Show the plan/result panel over the chart. */
  details?: boolean
  /** Draw the planned target line inside the box. */
  plannedTp?: boolean
}) {
  const { t: tr } = useT()
  const wrap = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(640)
  const [hover, setHover] = useState(false)
  useEffect(() => {
    const el = wrap.current
    if (!el) return
    const ro = new ResizeObserver(() => setWidth(el.clientWidth || 640))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])
  const bars = data.candles
  if (bars.length < 2) return <div className="grid h-40 place-items-center text-sm text-muted">{tr('No candles for this trade.')}</div>
  // A series that misses the trade would pin the box to an edge.
  const openSec = Date.parse(openTime) / 1000
  const closeSec = closeTime === null ? openSec : Date.parse(closeTime) / 1000
  const covered = closeSec >= bars[0][0] && openSec <= bars[bars.length - 1][0]
  const W = Math.max(320, Math.round(width))
  const H = tall ? Math.max(360, window.innerHeight - 240) : 240
  const GUTTER = 62
  const TOP = 10
  const BOTTOM = 20
  const lines = covered
    ? [
        entry,
        ...(exit === null ? [] : [exit]),
        ...(position ? [position.sl, ...(position.tp === null || !plannedTp ? [] : [position.tp])] : []),
      ]
    : []
  const lo = Math.min(...bars.map((b) => b[3]), ...lines)
  const hi = Math.max(...bars.map((b) => b[2]), ...lines)
  const pad = (hi - lo) * 0.04 || Math.abs(hi) * 1e-4 || 0.0001
  const top = hi + pad
  const bottom = lo - pad
  const plotW = W - GUTTER
  const step = plotW / bars.length
  const bodyW = Math.max(1, step * 0.6)
  const y = (p: number) => TOP + (H - TOP - BOTTOM) * (1 - (p - bottom) / (top - bottom))
  const x = (i: number) => step * (i + 0.5)
  const indexAt = (iso: string | null) => {
    if (!iso) return null
    const t = Date.parse(iso) / 1000
    const i = bars.findIndex((b) => b[0] > t)
    return i === -1 ? bars.length - 1 : Math.max(0, i - 1)
  }
  const decimals = hi - lo >= 100 ? 2 : hi - lo >= 1 ? 3 : 5
  const fmt = (v: number) => v.toFixed(decimals)
  const marks = !covered
    ? []
    : [
        { label: tr('in'), price: entry, index: indexAt(openTime), color: C.accent },
        ...(exit === null ? [] : [{ label: tr('out'), price: exit, index: indexAt(closeTime), color: win ? C.pos : C.neg }]),
      ]
  // R:R is always measured against the risk the trade started with.
  const risk = plan ? Math.abs(entry - plan.sl) : 0
  const planR = plan && plan.tp !== null && risk > 0 ? Math.abs(plan.tp - entry) / risk : null
  const resultR =
    plan && exit !== null && risk > 0 ? ((exit - entry) * (plan.direction === 'long' ? 1 : -1)) / risk : null
  // Like TradingView, the zone covers only the time the trade was open.
  const from = indexAt(openTime) ?? 0
  const to = exit === null ? bars.length - 1 : (indexAt(closeTime) ?? bars.length - 1)
  const boxX = step * Math.min(from, to)
  const boxW = Math.max(step, step * (Math.abs(to - from) + 1))
  // The zone ends where the trade actually closed; while it is open, the plan stands in.
  const zone = position ? tradeZone(position.direction, entry, position.sl, position.tp, exit) : null
  const gain = zone?.gain ?? null
  const stop = zone?.stop ?? entry
  const chipR = resultR ?? planR
  const chipW = resultR === null ? 34 : 44
  const chipX = Math.max(0, Math.min(boxX + boxW / 2 - chipW / 2, plotW - chipW))
  const chipY = Math.max(2, y(entry) - 16)
  // The target tag sits at the left end of its line so the line and candles stay readable.
  const tpLabel = planR !== null ? tr('TP {r}R', { r: planR.toFixed(2) }) : ''
  const tpW = tpLabel.length * 5.6 + 8
  const tpX = Math.max(0, Math.min(boxX + 3, plotW - tpW))
  const tpY = Math.max(2, Math.min(y(position?.tp ?? entry) - 14, H - BOTTOM - 15))
  // Labels for prices this close would print on top of each other.
  const labelY = new Map<string, number>()
  let prevY = -Infinity
  for (const m of [...marks].sort((a, b) => y(a.price) - y(b.price))) {
    const ly = Math.max(y(m.price) - 4, prevY + 11)
    labelY.set(m.label, ly)
    prevY = ly
  }
  // More scale values once the chart fills the window.
  const priceCount = tall ? Math.max(4, Math.min(9, Math.round((H - TOP - BOTTOM) / 90))) : 2
  const priceTicks = Array.from({ length: priceCount + 1 }, (_, i) => lo + ((hi - lo) * i) / priceCount)
  const tickCount = Math.max(4, Math.min(10, Math.round(plotW / 160)))
  const timeTicks = tall
    ? [...new Set(Array.from({ length: tickCount }, (_, i) => Math.round((i * (bars.length - 1)) / (tickCount - 1))))]
    : []
  return (
    <div ref={wrap} className="relative" onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        className="w-full"
        role="img"
        aria-label={tr('{period} price chart around the trade', { period: data.period })}
      >
        {position && covered && (
          <>
            {gain !== null && (
              <rect
                x={boxX}
                y={y(Math.max(entry, gain))}
                width={boxW}
                height={Math.abs(y(gain) - y(entry))}
                fill={C.pos}
                fillOpacity={0.16}
              />
            )}
            <rect
              x={boxX}
              y={y(Math.max(entry, stop))}
              width={boxW}
              height={Math.abs(y(stop) - y(entry))}
              fill={C.neg}
              fillOpacity={0.16}
            />
          </>
        )}
        {priceTicks.map((p, i) => (
          <g key={i}>
            <line x1={0} x2={plotW} y1={y(p)} y2={y(p)} stroke={C.grid} />
            <text x={plotW + 6} y={y(p) + 3.5} fill={C.muted} fontSize={10}>
              {fmt(p)}
            </text>
          </g>
        ))}
        {bars.map(([t, o, h, l, c], i) => {
          const color = c >= o ? C.pos : C.neg
          const topY = y(Math.max(o, c))
          const botY = y(Math.min(o, c))
          return (
            <g key={t}>
              <line x1={x(i)} x2={x(i)} y1={y(h)} y2={y(l)} stroke={color} strokeWidth={1.2} />
              <rect x={x(i) - bodyW / 2} y={topY} width={bodyW} height={Math.max(1.5, botY - topY)} fill={color} />
            </g>
          )
        })}
        {!covered && (
          <text x={plotW / 2} y={H / 2} textAnchor="middle" fill={C.muted} fontSize={12}>
            {tr('No candles around this trade')}
          </text>
        )}
        {marks.map((m) => (
          <g key={m.label}>
            <line x1={0} x2={plotW} y1={y(m.price)} y2={y(m.price)} stroke={m.color} strokeDasharray="4 3" />
            {m.index !== null && <circle cx={x(m.index)} cy={y(m.price)} r={3} fill={m.color} />}
            <text x={2} y={labelY.get(m.label) ?? y(m.price) - 4} fill={m.color} fontSize={10}>
              {m.label} {fmt(m.price)}
            </text>
          </g>
        ))}
        {position && covered && (
          <>
            {plannedTp && position.tp !== null && (
              <line x1={boxX} x2={boxX + boxW} y1={y(position.tp)} y2={y(position.tp)} stroke={C.accent} strokeDasharray="4 3" />
            )}
            {plannedTp && position.tp !== null && planR !== null && (
              <g>
                <rect x={tpX} y={tpY} width={tpW} height={13} rx={3} fill={C.page} fillOpacity={0.9} stroke={C.accent} strokeOpacity={0.5} />
                <text x={tpX + 4} y={tpY + 9.5} fill={C.accent} fontSize={10}>
                  {tpLabel}
                </text>
              </g>
            )}
            {chipR !== null && (resultR !== null || hover) && (
              <g>
                <rect x={chipX} y={chipY} width={chipW} height={14} rx={3} fill={resultR === null ? C.accent : resultR >= 0 ? C.pos : C.neg} />
                <text x={chipX + 4} y={chipY + 10} fill="#fff" fontSize={10}>
                  {resultR === null ? chipR.toFixed(2) : `${resultR >= 0 ? '+' : ''}${resultR.toFixed(2)}R`}
                </text>
              </g>
            )}
          </>
        )}
        {timeTicks.slice(1, -1).map((i) => (
          <text key={i} x={x(i)} y={H - 6} textAnchor="middle" fill={C.muted} fontSize={10}>
            {dt(new Date(bars[i][0] * 1000).toISOString(), 'HH:mm')}
          </text>
        ))}
        <text x={0} y={H - 6} fill={C.muted} fontSize={10}>
          {dt(new Date(bars[0][0] * 1000).toISOString(), 'd MMM HH:mm')}
        </text>
        <text x={plotW} y={H - 6} textAnchor="end" fill={C.muted} fontSize={10}>
          {dt(new Date(bars[bars.length - 1][0] * 1000).toISOString(), 'd MMM HH:mm')}
        </text>
      </svg>
      {plan && details && (
        <div className="pointer-events-none absolute top-1 left-1 rounded-lg border border-border bg-page/90 px-2.5 py-1.5 text-xs leading-5 shadow-lg">
          <div className="font-medium text-ink">{plan.direction === 'long' ? tr('Long') : tr('Short')}</div>
          {planR !== null && <div className="text-ink-2">{tr('Plan {r}', { r: planR.toFixed(2) })}</div>}
          {resultR !== null && (
            <div className={resultR >= 0 ? 'text-pos' : 'text-neg'}>
              {tr('Result {sign}{r}R', { sign: resultR >= 0 ? '+' : '', r: resultR.toFixed(2) })}
            </div>
          )}
          <div className="text-muted">
            {tr('SL {price}', { price: fmt(plan.sl) })}
            {plan.tp === null ? '' : ` · ${tr('TP {price}', { price: fmt(plan.tp) })}`}
          </div>
        </div>
      )}
      <div className="mt-1 flex justify-between text-xs text-muted">
        <span>{data.period}</span>
        <span>{position && planR !== null ? tr('Plan {r}', { r: planR.toFixed(2) }) : tr('Captured when the position closed')}</span>
      </div>
    </div>
  )
}
