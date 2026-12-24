import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import clsx from 'clsx'
import { toBlob } from 'html-to-image'
import { ArrowLeft, Camera, Check, Copy, Download, Eye, EyeOff, ImagePlus, Maximize2, Minimize2, Pencil, Sparkles, Star, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState, type ClipboardEvent, type DragEvent, type ReactNode } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { CandleChart, ExcursionBar } from '../components/charts'
import { TagPicker } from '../components/TagPicker'
import { Badge, Button, Card, ErrorBox, Field, inputCls, Modal, PageHeader, Pnl, SeverityBadge, SideBadge, Spinner } from '../components/ui'
import { api } from '../lib/api'
import { closeReason, dt, duration, money, price, rMult } from '../lib/format'
import { flagTitle } from '../lib/flags'
import { useT } from '../lib/i18n'
import type { Journal, TradeDetail } from '../lib/types'

const TF_KEY = 'tj.candleTf'
const POS_KEY = 'tj.chartPosition'
const DET_KEY = 'tj.chartDetails'
const PRIV_KEY = 'tj.chartPrivate'
const PLAN_KEY = 'tj.chartPlannedTp'

function loadTf(): string | null {
  try {
    return localStorage.getItem(TF_KEY)
  } catch {
    return null
  }
}

function loadFlag(key: string): boolean {
  try {
    return localStorage.getItem(key) === '1'
  } catch {
    return false
  }
}

function saveFlag(key: string, on: boolean) {
  try {
    localStorage.setItem(key, on ? '1' : '0')
  } catch {
    /* storage unavailable */
  }
}

/** The planned TP line is shown until the user turns it off. */
function loadPlan(): boolean {
  try {
    return localStorage.getItem(PLAN_KEY) !== '0'
  } catch {
    return true
  }
}

/** The chart card's own state, kept in `config.json` so it survives a restart. */
interface ChartPrefs {
  tf: string | null
  position: boolean
  details: boolean
  private: boolean
  plannedTp: boolean
}

function loadChart(): ChartPrefs {
  return { tf: loadTf(), position: loadFlag(POS_KEY), details: loadFlag(DET_KEY), private: loadFlag(PRIV_KEY), plannedTp: loadPlan() }
}

function saveChart(p: ChartPrefs) {
  try {
    if (p.tf) localStorage.setItem(TF_KEY, p.tf)
    else localStorage.removeItem(TF_KEY)
  } catch {
    /* storage unavailable */
  }
  saveFlag(POS_KEY, p.position)
  saveFlag(DET_KEY, p.details)
  saveFlag(PRIV_KEY, p.private)
  saveFlag(PLAN_KEY, p.plannedTp)
}

function chartBody(p: ChartPrefs) {
  return {
    chart_tf: p.tf,
    chart_position: p.position,
    chart_details: p.details,
    chart_private: p.private,
    chart_planned_tp: p.plannedTp,
  }
}

/** localStorage resets with the desktop's random port, so `config.json` is the real store. */
function useChartPrefs(): [ChartPrefs, (patch: Partial<ChartPrefs>) => void] {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const [chart, setChart] = useState<ChartPrefs>(loadChart)
  const touched = useRef(false)
  useEffect(() => {
    if (touched.current || !data) return
    touched.current = true
    if (data.chart_position !== null) {
      const stored: ChartPrefs = {
        tf: data.chart_tf,
        position: data.chart_position,
        details: data.chart_details ?? false,
        private: data.chart_private ?? false,
        plannedTp: data.chart_planned_tp ?? true,
      }
      setChart(stored)
      saveChart(stored)
      return
    }
    // First run after the config file appeared: keep the old localStorage choice.
    const current = loadChart()
    setChart(current)
    api
      .patchPrefs(chartBody(current))
      .then((next) => qc.setQueryData(['prefs'], next))
      .catch(() => {})
  }, [data, qc])
  const update = (patch: Partial<ChartPrefs>) => {
    touched.current = true
    setChart((old) => {
      const next = { ...old, ...patch }
      saveChart(next)
      api
        .patchPrefs(chartBody(next))
        .then((prefs) => qc.setQueryData(['prefs'], prefs))
        .catch(() => {})
      return next
    })
  }
  return [chart, update]
}

/** The candles the EA exported for this trade, with a timeframe switcher. */
function TradeChart({ t }: { t: TradeDetail }) {
  const { t: tr } = useT()
  const [chart, setChart] = useChartPrefs()
  const [expanded, setExpanded] = useState(false)
  const [shooting, setShooting] = useState(false)
  const [menu, setMenu] = useState(false)
  const [toast, setToast] = useState<string | null>(null)
  const cardRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!toast) return
    const id = setTimeout(() => setToast(null), 6000)
    return () => clearTimeout(id)
  }, [toast])
  // A PNG of the card alone: transparent outside its rounded corners, no header buttons.
  const snapshot = async (how: 'copy' | 'download') => {
    const node = cardRef.current
    if (!node || shooting) return
    setShooting(true)
    setMenu(false)
    try {
      const blob = await toBlob(node, {
        pixelRatio: 2,
        filter: (n) => !(n as HTMLElement).dataset?.shot,
      })
      if (!blob) return
      if (how === 'copy') {
        try {
          await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })])
          setToast(tr('Image copied to clipboard.'))
          return
        } catch {
          /* clipboard blocked: fall back to a file */
        }
      }
      const name = `${t.instrument.replace(/[^\w.-]+/g, '_')}-${t.open_time.slice(0, 10)}.png`
      const { path } = await api.saveSnapshot(blob, name)
      setToast(tr('Image saved to {path}', { path }))
    } catch (err) {
      setToast(tr('Could not save the image: {error}', { error: err instanceof Error ? err.message : String(err) }))
    } finally {
      setShooting(false)
    }
  }
  useEffect(() => {
    if (!expanded) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (menu) setMenu(false)
        else setExpanded(false)
        return
      }
      if (!e.ctrlKey || e.altKey || e.shiftKey) return
      if (e.code !== 'KeyC' && e.code !== 'KeyD') return
      e.preventDefault()
      void snapshot(e.code === 'KeyC' ? 'copy' : 'download')
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [expanded, menu, snapshot])
  const series = t.candles
  if (series.length === 0) return null
  const chosen =
    series.find((s) => s.period === chart.tf) ?? series.find((s) => s.period === 'M15') ?? series[0]
  const pick = (period: string) => setChart({ tf: period })
  // The plan the trade started with; a stop added later still defines 1R.
  const sl = t.initial_sl ?? t.risk_sl
  const tp = t.initial_tp ?? t.final_tp
  const plan = sl !== null ? { direction: t.direction, sl, tp } : null
  // The browser's zone, so an expanded chart is unambiguous in a screenshot.
  const zone = Intl.DateTimeFormat(undefined, { timeZoneName: 'short' })
    .formatToParts(new Date())
    .find((p) => p.type === 'timeZoneName')?.value
  return (
    <div className={expanded ? 'fixed inset-0 z-40 overflow-y-auto bg-page px-4 py-6 md:left-60 md:px-8 md:py-8' : ''}>
      <div ref={cardRef} className="overflow-hidden rounded-2xl bg-page">
        <Card
          title={
            expanded ? (
              <div className="flex min-w-0 flex-col gap-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xl font-semibold text-ink">{t.instrument}</span>
                  <SideBadge direction={t.direction} />
                  <Badge>{t.source === 'mt5' ? 'MT5' : tr('Manual')}</Badge>
                </div>
                <div className="text-xs font-normal text-muted">
                  {dt(t.open_time)} → {t.close_time ? dt(t.close_time) : tr('still open')}
                  {zone ? ` (${zone})` : ''}
                  {!chart.private && ` · ${t.account.name}`}
                  {!chart.private && t.account.login && !t.account.name.includes(t.account.login)
                    ? ` · ${t.account.login}`
                    : ''}
                </div>
              </div>
            ) : (
              tr('Chart')
            )
          }
          action={
            <div className="flex items-center gap-1" data-shot="1">
              {expanded && (
                <div className="relative">
                  <button
                    onClick={() => setMenu((v) => !v)}
                    disabled={shooting}
                    title={tr('Chart snapshot')}
                    aria-label={tr('Chart snapshot')}
                    aria-expanded={menu}
                    className="rounded-md p-1.5 text-muted transition-colors hover:text-ink disabled:opacity-50"
                  >
                    <Camera size={17} />
                  </button>
                  {menu && (
                    <>
                      <div className="fixed inset-0 z-10" onClick={() => setMenu(false)} />
                      <div className="absolute right-0 top-full z-20 mt-2 w-64 rounded-lg border border-border bg-surface-2 py-2 shadow-xl">
                        <div className="px-3 pb-1.5 text-[11px] font-medium tracking-wide text-muted uppercase">
                          {tr('Chart snapshot')}
                        </div>
                        <button
                          onClick={() => void snapshot('download')}
                          className="flex w-full items-center gap-3 px-3 py-2 text-left text-sm text-ink-2 hover:bg-surface-3"
                        >
                          <Download size={16} className="text-muted" aria-hidden />
                          <span className="flex-1">{tr('Download image')}</span>
                          <span className="text-xs text-muted">Ctrl + D</span>
                        </button>
                        <button
                          onClick={() => void snapshot('copy')}
                          className="flex w-full items-center gap-3 px-3 py-2 text-left text-sm text-ink-2 hover:bg-surface-3"
                        >
                          <Copy size={16} className="text-muted" aria-hidden />
                          <span className="flex-1">{tr('Copy image')}</span>
                          <span className="text-xs text-muted">Ctrl + C</span>
                        </button>
                      </div>
                    </>
                  )}
                </div>
              )}
              {expanded && (
                <button
                  onClick={() => setChart({ private: !chart.private })}
                  title={tr(chart.private ? 'Show the account name and number' : 'Hide the account name and number')}
                  aria-label={tr(chart.private ? 'Show the account name and number' : 'Hide the account name and number')}
                  className="rounded-md p-1.5 text-muted transition-colors hover:text-ink"
                >
                  {chart.private ? <EyeOff size={17} /> : <Eye size={17} />}
                </button>
              )}
              <button
                onClick={() => {
                  setExpanded((v) => !v)
                  setMenu(false)
                }}
                title={tr(expanded ? 'Back to the page (Esc)' : 'Expand to the whole workspace')}
                aria-label={tr(expanded ? 'Collapse the chart' : 'Expand the chart')}
                className="rounded-md p-1.5 text-muted transition-colors hover:text-ink"
              >
                {expanded ? <Minimize2 size={17} /> : <Maximize2 size={17} />}
              </button>
            </div>
          }
        >
          <div className="mb-3 flex flex-wrap items-center gap-2">
            {series.length > 1 && (
              <div className="flex flex-wrap gap-1">
                {series.map((s) => (
                  <button
                    key={s.period}
                    onClick={() => pick(s.period)}
                    className={clsx('rounded-md px-2.5 py-1 text-xs', s.period === chosen.period ? 'bg-surface-3 text-ink' : 'text-muted hover:text-ink')}
                  >
                    {s.period}
                  </button>
                ))}
              </div>
            )}
            {sl !== null && (
              <div className="ml-auto flex items-center gap-3">
                <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted">
                  <input
                    type="checkbox"
                    className="size-3.5 accent-accent"
                    checked={chart.position}
                    onChange={(e) => setChart({ position: e.target.checked })}
                  />
                  {tr('Position')}
                </label>
                <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted">
                  <input
                    type="checkbox"
                    className="size-3.5 accent-accent"
                    checked={chart.details}
                    onChange={(e) => setChart({ details: e.target.checked })}
                  />
                  {tr('Details')}
                </label>
                {plan?.tp != null && (
                  <label className="flex cursor-pointer items-center gap-1.5 text-xs text-muted">
                    <input
                      type="checkbox"
                      className="size-3.5 accent-accent"
                      checked={chart.plannedTp}
                      onChange={(e) => setChart({ plannedTp: e.target.checked })}
                    />
                    {tr('Show planned TP')}
                  </label>
                )}
              </div>
            )}
          </div>
          <CandleChart
            data={chosen}
            entry={t.entry_price}
            exit={t.exit_price}
            openTime={t.open_time}
            closeTime={t.close_time}
            win={t.net_pnl >= 0}
            position={chart.position ? plan : null}
            plan={plan}
            plannedTp={chart.plannedTp}
            tall={expanded}
            details={chart.details}
          />
        </Card>
      </div>
      {toast && (
        <div
          role="status"
          onClick={() => setToast(null)}
          className="fixed bottom-6 right-6 z-50 max-w-md cursor-pointer break-all rounded-lg border border-border bg-surface px-4 py-2.5 text-sm text-ink shadow-lg"
        >
          {toast}
        </div>
      )}
    </div>
  )
}

export function TradeDetailPage() {
  const id = Number(useParams().id)
  const { data, isLoading, error } = useQuery({ queryKey: ['trade', id], queryFn: () => api.trade(id) })
  if (isLoading) return <Spinner />
  if (error) return <ErrorBox error={error} />
  if (!data) return null
  return <TradeView trade={data} />
}

function Metric({ label, value, className }: { label: string; value: ReactNode; className?: string }) {
  return (
    <div>
      <dt className="text-xs text-muted">{label}</dt>
      <dd className={clsx('num mt-0.5 text-sm text-ink', className)}>{value}</dd>
    </div>
  )
}

function TradeView({ trade: t }: { trade: TradeDetail }) {
  const { t: tr } = useT()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const [editing, setEditing] = useState(false)
  const [asked, setAsked] = useState(false)
  useEffect(() => {
    if (!asked) return
    const timer = setTimeout(() => setAsked(false), 1500)
    return () => clearTimeout(timer)
  }, [asked])
  const askClaude = () => {
    const shots = t.screenshot_count > 0 ? ', look at its screenshots with get_screenshot' : ''
    const prompt = `Review trade ${t.id} (${t.instrument} ${t.direction}${t.status === 'open' ? ', still open' : ', closed'}). Call get_trade with trade_id=${t.id}${shots}, then save_trade_feedback with what to keep and what to fix.`
    navigator.clipboard.writeText(prompt).then(() => setAsked(true))
  }
  const net = t.status === 'open' ? t.floating_pnl : t.net_pnl
  const del = useMutation({
    mutationFn: () => api.deleteTrade(t.id),
    onSuccess: () => {
      qc.invalidateQueries()
      navigate('/trades')
    },
  })
  const slMoved = t.risk_sl !== null && t.final_sl !== null && t.risk_sl !== t.final_sl
  const slNote =
    t.sl_source === 'entry'
      ? tr('on the order')
      : t.sl_source === 'added'
        ? tr('added {duration} after entry', { duration: duration(t.sl_delay_seconds) })
        : t.sl_source === 'close'
          ? tr('not on the order; seen at close')
          : t.final_sl !== null
            ? tr('trailed by close; original risk unknown')
            : tr('none')

  return (
    <>
      <Link to="/trades" className="mb-3 inline-flex items-center gap-1 text-sm text-muted hover:text-ink">
        <ArrowLeft size={14} /> {tr('Trades')}
      </Link>
      <PageHeader
        title={
          <span className="flex items-center gap-2.5">
            <Link to={`/instruments/${t.instrument}`} className="hover:text-accent">
              {t.instrument}
            </Link>
            <SideBadge direction={t.direction} />
            {t.status === 'open' && <Badge tone="warn">{tr('Open')}</Badge>}
            <Badge>{t.source === 'mt5' ? 'MT5' : tr('Manual')}</Badge>
          </span>
        }
        sub={`${dt(t.open_time)} → ${t.close_time ? dt(t.close_time) : tr('still open')} · ${t.account.name}`}
      >
        <div className="flex items-center gap-3">
          <Button size="sm" onClick={askClaude} aria-label={tr('Copy a prompt for Claude about this trade')}>
            {asked ? <Check size={14} /> : <Sparkles size={14} />} {asked ? tr('Copied') : tr('Ask Claude')}
          </Button>
          <div className="text-right">
            <Pnl value={net} className="text-2xl font-semibold" />
            <div className="text-sm text-muted">{t.status === 'open' ? tr('floating') : rMult(t.r_multiple)}</div>
          </div>
        </div>
      </PageHeader>

      <div className="grid gap-4 lg:grid-cols-3">
        <div className="space-y-4 lg:col-span-2">
          <Card title={tr('Execution')}>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-4">
              <Metric label={tr('Entry')} value={price(t.entry_price)} />
              <Metric label={tr('Exit')} value={price(t.exit_price)} />
              <Metric label={tr('Size')} value={`${t.volume} ${tr('lots')}`} />
              <Metric label={tr('Held')} value={duration(t.holding_seconds)} />
              <Metric
                label={tr('Stop-loss (1R)')}
                value={
                  <>
                    {slMoved ? `${price(t.risk_sl)} → ${price(t.final_sl)}` : price(t.risk_sl ?? t.final_sl)}
                    <span className={clsx('block text-xs', t.sl_source === 'entry' ? 'text-muted' : 'text-warn')}>{slNote}</span>
                  </>
                }
              />
              <Metric label={tr('Take-profit')} value={price(t.initial_tp)} />
              <Metric label={tr('Closed by')} value={closeReason(t.close_reason)} />
              <Metric label={tr('Session')} value={tr(t.session ?? '-')} />
              <Metric label={tr('Gross')} value={money(t.gross_pnl)} />
              <Metric label={tr('Commission')} value={money(t.commission)} />
              <Metric label={tr('Swap')} value={money(t.swap)} />
              <Metric label={tr('Points')} value={t.points !== null ? t.points.toFixed(0) : '—'} />
            </dl>
            {t.mfe_points !== null && t.mae_points !== null && t.points !== null && (
              <div className="mt-5">
                <div className="mb-2 text-xs text-muted">{tr('Price excursion while open')}</div>
                <ExcursionBar mae={t.mae_points} mfe={t.mfe_points} result={t.points} />
              </div>
            )}
          </Card>

          <TradeChart t={t} />

          <JournalForm trade={t} />
          <Screenshots trade={t} />

          {t.deals.length > 0 && (
            <Card title={tr('MT5 deals')}>
              <div className="overflow-x-auto">
                <table className="w-full text-sm">
                  <thead>
                    <tr className="text-left text-xs text-muted">
                      {['Time', 'Deal', 'Type', 'Volume', 'Price', 'SL', 'TP', 'Profit', 'Costs', 'Reason'].map((h) => (
                        <th key={h} className="pb-2 font-medium">
                          {tr(h)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody className="num text-ink-2">
                    {t.deals.map((d) => (
                      <tr key={d.ticket} className="border-t border-border/60">
                        <td className="py-1.5 pr-3 whitespace-nowrap">{dt(d.time, 'd MMM HH:mm:ss')}</td>
                        <td className="pr-3">#{d.ticket}</td>
                        <td className="pr-3">
                          {d.type} {d.entry}
                        </td>
                        <td className="pr-3">{d.volume}</td>
                        <td className="pr-3">{price(d.price)}</td>
                        <td className="pr-3">{price(d.sl)}</td>
                        <td className="pr-3">{price(d.tp)}</td>
                        <td className="pr-3">
                          <Pnl value={d.profit} />
                        </td>
                        <td className="pr-3">{money(d.commission + d.swap)}</td>
                        <td>{d.reason}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Card>
          )}
        </div>

        <div className="space-y-4">
          <Card title={<span className="inline-flex items-center gap-1.5"><Sparkles size={14} className="text-accent" /> {tr('AI feedback')}</span>}>
            {t.journal.ai_feedback ? (
              <>
                <p className="text-sm leading-relaxed whitespace-pre-line text-ink-2">{t.journal.ai_feedback}</p>
                <div className="mt-2 text-xs text-muted">{dt(t.journal.ai_feedback_at)}</div>
              </>
            ) : (
              <p className="text-sm text-muted">
                {tr('Ask Claude to review it: run the {prompt} prompt with trade id {id}, or just say "review trade {id}".', { prompt: 'trade_review', id: t.id })}
              </p>
            )}
          </Card>
          <Card title={tr('Red flags on this trade')}>
            {t.flags.length === 0 ? (
              <p className="text-sm text-muted">{tr('None.')}</p>
            ) : (
              <ul className="space-y-2">
                {t.flags.map((f) => (
                  <li key={f.code + f.title} className="flex items-center justify-between gap-2 text-sm">
                    {flagTitle(f)}
                    <SeverityBadge severity={f.severity} />
                  </li>
                ))}
              </ul>
            )}
          </Card>
          {t.source === 'manual' && (
            <div className="flex flex-wrap gap-2">
              <Button onClick={() => setEditing(true)}>
                <Pencil size={14} /> {tr('Edit trade')}
              </Button>
              <Button variant="danger" onClick={() => confirm(tr('Delete this manually logged trade?')) && del.mutate()}>
                <Trash2 size={14} /> {tr('Delete trade')}
              </Button>
            </div>
          )}
        </div>
      </div>
      {editing && <EditTradeModal trade={t} onClose={() => setEditing(false)} />}
    </>
  )
}

function EditTradeModal({ trade, onClose }: { trade: TradeDetail; onClose: () => void }) {
  const { t: tr } = useT()
  const qc = useQueryClient()
  const local = (iso: string | null) => (iso ? iso.slice(0, 19) : '')
  const [form, setForm] = useState<Record<string, string>>({
    symbol: trade.symbol,
    direction: trade.direction,
    entry_price: String(trade.entry_price),
    exit_price: trade.exit_price === null ? '' : String(trade.exit_price),
    volume: String(trade.volume),
    open_time: local(trade.open_time),
    close_time: local(trade.close_time),
    stop_loss: trade.initial_sl === null ? '' : String(trade.initial_sl),
    take_profit: trade.initial_tp === null ? '' : String(trade.initial_tp),
    pnl: String(trade.gross_pnl),
    commission: String(trade.commission),
  })
  const num = (k: string) => (form[k] ? Number(form[k]) : null)
  const save = useMutation({
    mutationFn: () =>
      api.updateTrade(trade.id, {
        symbol: form.symbol,
        direction: form.direction,
        entry_price: Number(form.entry_price),
        exit_price: num('exit_price'),
        volume: num('volume'),
        stop_loss: num('stop_loss'),
        take_profit: num('take_profit'),
        pnl: num('pnl'),
        commission: num('commission') ?? 0,
        open_time: form.open_time || null,
        close_time: form.close_time || null,
      }),
    onSuccess: () => {
      qc.invalidateQueries()
      onClose()
    },
  })
  const input = (k: string, label: string, type = 'number') => (
    <Field label={label}>
      <input className={inputCls} type={type} step="any" value={form[k] ?? ''} onChange={(e) => setForm({ ...form, [k]: e.target.value })} />
    </Field>
  )
  return (
    <Modal open onClose={onClose} title={tr('Edit manual trade')}>
      <form
        onSubmit={(e) => {
          e.preventDefault()
          save.mutate()
        }}
        className="space-y-3"
      >
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          {input('symbol', tr('Instrument'), 'text')}
          <Field label={tr('Side')}>
            <select className={inputCls} value={form.direction} onChange={(e) => setForm({ ...form, direction: e.target.value })}>
              <option value="long">{tr('Long')}</option>
              <option value="short">{tr('Short')}</option>
            </select>
          </Field>
          {input('volume', tr('Lots'))}
          {input('pnl', tr('P&L (money)'))}
          {input('entry_price', tr('Entry'))}
          {input('exit_price', tr('Exit'))}
          {input('stop_loss', tr('Stop-loss'))}
          {input('take_profit', tr('Take-profit'))}
          <div className="col-span-2">{input('open_time', tr('Opened'), 'datetime-local')}</div>
          <div className="col-span-2">{input('close_time', tr('Closed'), 'datetime-local')}</div>
        </div>
        {input('commission', tr('Commission'))}
        {save.error && <ErrorBox error={save.error} />}
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={onClose}>
            {tr('Cancel')}
          </Button>
          <Button type="submit" variant="primary" disabled={save.isPending}>
            {tr('Save')}
          </Button>
        </div>
      </form>
    </Modal>
  )
}

function JournalForm({ trade }: { trade: TradeDetail }) {
  const { t: tr } = useT()
  const qc = useQueryClient()
  const { data: tags } = useQuery({ queryKey: ['tags'], queryFn: api.tags })
  const [j, setJ] = useState<Journal>(trade.journal)
  // No Save button: leaving the page writes whatever changed.
  const dirty = useRef(false)
  const latest = useRef(j)
  latest.current = j
  useEffect(() => {
    setJ(trade.journal)
    dirty.current = false
  }, [trade.journal])
  const update = (patch: Partial<Journal>) => {
    const next = { ...latest.current, ...patch }
    latest.current = next
    setJ(next)
    dirty.current = true
  }
  useEffect(() => {
    const flush = () => {
      if (!dirty.current) return
      const v = latest.current
      dirty.current = false
      api
        .patchJournal(
          trade.id,
          {
            setup: v.setup,
            emotions: v.emotions,
            mistakes: v.mistakes,
            notes: v.notes,
            rating: v.rating,
            followed_plan: v.followed_plan,
          },
          // keepalive lets the request finish while the window closes.
          true,
        )
        .then((data) => {
          qc.setQueryData(['trade', trade.id], data)
          qc.invalidateQueries({ queryKey: ['tags'] })
          qc.invalidateQueries({ queryKey: ['trades'] })
        })
        .catch((err) => console.error('Could not save the journal', err))
    }
    window.addEventListener('pagehide', flush)
    return () => {
      window.removeEventListener('pagehide', flush)
      flush()
    }
  }, [trade.id, qc])
  return (
    <Card title={tr('Journal')}>
      <div className="space-y-4">
        <div className="grid gap-4 sm:grid-cols-3">
          <Field label={tr('Setup')}>
            <input className={inputCls} list="setup-options" value={j.setup ?? ''} onChange={(e) => update({ setup: e.target.value || null })} placeholder={tr('e.g. Pullback')} />
            <datalist id="setup-options">
              {tags?.setup.map((s) => (
                <option key={s} value={s} />
              ))}
            </datalist>
          </Field>
          <Field label={tr('Execution rating')}>
            <div className="flex h-9 items-center gap-1" role="radiogroup" aria-label={tr('Rating')}>
              {[1, 2, 3, 4, 5].map((n) => (
                <button key={n} type="button" role="radio" aria-checked={j.rating === n} aria-label={tr('{n} of 5', { n })} onClick={() => update({ rating: j.rating === n ? null : n })}>
                  <Star size={18} className={clsx(j.rating !== null && n <= j.rating ? 'fill-warn text-warn' : 'text-muted')} />
                </button>
              ))}
            </div>
          </Field>
          <Field label={tr('Followed my plan?')}>
            <select
              className={inputCls}
              value={j.followed_plan === null ? '' : String(j.followed_plan)}
              onChange={(e) => update({ followed_plan: e.target.value === '' ? null : e.target.value === 'true' })}
            >
              <option value="">—</option>
              <option value="true">{tr('Yes')}</option>
              <option value="false">{tr('No')}</option>
            </select>
          </Field>
        </div>
        <Field label={tr('Emotions')}>
          <TagPicker options={tags?.emotion ?? []} value={j.emotions} onChange={(emotions) => update({ emotions })} />
        </Field>
        <Field label={tr('Mistakes')}>
          <TagPicker options={tags?.mistake ?? []} value={j.mistakes} onChange={(mistakes) => update({ mistakes })} tone="neg" />
        </Field>
        <Field label={tr('Notes')}>
          <textarea className={inputCls} rows={4} value={j.notes ?? ''} onChange={(e) => update({ notes: e.target.value || null })} placeholder={tr("Why you took it, how you managed it, what you'd do differently…")} />
        </Field>
      </div>
    </Card>
  )
}

function Screenshots({ trade }: { trade: TradeDetail }) {
  const { t: tr } = useT()
  const qc = useQueryClient()
  const fileRef = useRef<HTMLInputElement>(null)
  const [zoom, setZoom] = useState<string | null>(null)
  const [dragging, setDragging] = useState(false)
  useEffect(() => {
    if (!zoom) return
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setZoom(null)
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [zoom])
  const refresh = () => qc.invalidateQueries({ queryKey: ['trade', trade.id] })
  const upload = useMutation({
    mutationFn: async (files: File[]) => {
      for (const f of files) await api.uploadScreenshot(trade.id, f)
    },
    onSuccess: refresh,
  })
  const remove = useMutation({ mutationFn: (id: number) => api.deleteScreenshot(id), onSuccess: refresh })
  const images = (list: FileList | null | undefined) => Array.from(list ?? []).filter((f) => f.type.startsWith('image/'))
  const onDrop = (e: DragEvent) => {
    e.preventDefault()
    setDragging(false)
    const files = images(e.dataTransfer.files)
    if (files.length) upload.mutate(files)
  }
  const onPaste = (e: ClipboardEvent) => {
    const files = images(e.clipboardData.files)
    if (files.length) upload.mutate(files)
  }
  return (
    <Card title={tr('Screenshots')}>
      <div
        tabIndex={0}
        onPaste={onPaste}
        onDragOver={(e) => {
          e.preventDefault()
          setDragging(true)
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={onDrop}
        className={clsx('rounded-lg outline-none focus-visible:ring-1 focus-visible:ring-accent', dragging && 'ring-1 ring-accent')}
      >
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          {trade.screenshots.map((s) => (
            <figure key={s.id} className="group relative overflow-hidden rounded-lg border border-border">
              <button className="block w-full" onClick={() => setZoom(s.url)} aria-label={tr('Enlarge screenshot')}>
                <img src={s.url} alt={s.caption ?? tr('Trade screenshot')} className="aspect-video w-full object-cover" />
              </button>
              <button
                aria-label={tr('Delete screenshot')}
                onClick={() => confirm(tr('Delete this screenshot?')) && remove.mutate(s.id)}
                className="absolute top-1.5 right-1.5 rounded-md bg-black/60 p-1 text-ink opacity-0 group-hover:opacity-100 focus:opacity-100"
              >
                <Trash2 size={13} />
              </button>
              {s.caption && <figcaption className="px-2 py-1 text-xs text-muted">{s.caption}</figcaption>}
            </figure>
          ))}
          <button
            onClick={() => fileRef.current?.click()}
            className="flex aspect-video flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed border-border text-xs text-muted hover:border-accent hover:text-ink"
          >
            <ImagePlus size={18} />
            {upload.isPending ? tr('Uploading…') : tr('Add, drop or paste')}
          </button>
        </div>
        <input
          ref={fileRef}
          type="file"
          accept="image/*"
          multiple
          hidden
          onChange={(e) => {
            const files = images(e.target.files)
            if (files.length) upload.mutate(files)
            e.target.value = ''
          }}
        />
      </div>
      {upload.error && <div className="mt-2"><ErrorBox error={upload.error} /></div>}
      {zoom && (
        <div className="fixed inset-0 z-40 flex flex-col bg-page px-4 py-6 md:left-60 md:px-8 md:py-8">
          <div className="mb-3 flex items-center justify-between gap-3">
            <h2 className="text-sm font-medium text-ink-2">{tr('Screenshot')}</h2>
            <button
              onClick={() => setZoom(null)}
              title={tr('Back to the page (Esc)')}
              aria-label={tr('Close screenshot')}
              className="rounded-md p-1.5 text-muted transition-colors hover:text-ink"
            >
              <Minimize2 size={17} />
            </button>
          </div>
          <img src={zoom} alt={tr('Trade screenshot')} className="min-h-0 w-full flex-1 rounded-2xl object-contain" />
        </div>
      )}
    </Card>
  )
}
