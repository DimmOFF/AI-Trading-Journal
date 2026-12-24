import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import clsx from 'clsx'
import { BellOff, BellRing, ChevronDown, ChevronRight, ChevronUp, Copy, Newspaper, RefreshCw, Search, Sparkles } from 'lucide-react'
import { Fragment, useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { Badge, Button, Card, Empty, ErrorBox, Modal, PageHeader, Skeleton, inputCls } from '../components/ui'
import { useAccount } from '../lib/account'
import { api } from '../lib/api'
import { ago, dt, until } from '../lib/format'
import { useT } from '../lib/i18n'
import { assetMoves, assetsFor, briefFor, claudePrompt, dayPlan, forecastNote, recentPastIds, riskWindow, weekPlan, type AssetMove } from '../lib/news'
import type { NewsEvent } from '../lib/types'

type Range = 'day' | 'week' | 'all'
type Impact = 'High' | 'Medium' | 'Low'
type Source = 'forexfactory' | 'tradingview'

const RANGES: { key: Range; label: string }[] = [
  { key: 'day', label: 'Today' },
  { key: 'week', label: 'This week' },
  { key: 'all', label: 'All' },
]
const IMPACTS: Impact[] = ['High', 'Medium', 'Low']
const SOURCES: { key: Source; label: string; hint: string }[] = [
  {
    key: 'forexfactory',
    label: 'ForexFactory',
    hint: 'A short weekly list without actual prints',
  },
  {
    key: 'tradingview',
    label: 'TradingView',
    hint: 'A month of events with actual, forecast and previous prints',
  },
]

function startOfDay(date: Date): Date {
  const d = new Date(date)
  d.setHours(0, 0, 0, 0)
  return d
}

function startOfWeek(date: Date): Date {
  const d = startOfDay(date)
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7))
  return d
}

function impactTone(impact: string): 'neutral' | 'neg' | 'warn' {
  if (impact === 'High') return 'neg'
  if (impact === 'Medium') return 'warn'
  return 'neutral'
}

/** Selected filter chips use the same colours as the badges in the list. */
const IMPACT_CHIP: Record<ReturnType<typeof impactTone>, string> = {
  neg: 'bg-neg/12 text-neg ring-neg/20',
  warn: 'bg-warn/12 text-warn ring-warn/20',
  neutral: 'bg-surface-3/70 text-ink-2 ring-white/5',
}

const isToday = (iso: string) => new Date(iso).toDateString() === new Date().toDateString()

function NowLine() {
  const { t: tr } = useT()
  return (
    <li className="flex items-center gap-2 py-1.5" aria-hidden>
      <span className="h-px flex-1 bg-accent/40" />
      <span className="text-[10px] font-semibold tracking-wider text-accent uppercase">{tr('Now')}</span>
      <span className="h-px flex-1 bg-accent/40" />
    </li>
  )
}

/** A print column: fixed width, right-aligned, a dash when the feed has nothing. */
function Print({ value, className }: { value: string | null; className?: string }) {
  return (
    <span
      className={clsx(
        'num w-14 shrink-0 truncate text-right text-[11px] sm:w-16',
        value ? 'text-ink-2' : 'text-muted/50',
        className,
      )}
    >
      {value ?? '—'}
    </span>
  )
}

function AssetArrows({ moves }: { moves: AssetMove[] }) {
  if (moves.length === 0) return null
  return (
    <span className="mt-1 flex flex-wrap gap-x-3 gap-y-1">
      {moves.map((move) => (
        <span key={move.symbol} className="num text-[11px] text-ink-2">
          {move.symbol}
          {move.up !== null && (
            <span className={clsx('ml-1', move.up ? 'text-pos' : 'text-neg')}>
              {move.up ? '↑' : '↓'}
              {move.hedged ? '*' : ''}
            </span>
          )}
        </span>
      ))}
    </span>
  )
}

function EventRow({
  event,
  minutes,
  past,
  showActual,
}: {
  event: NewsEvent
  minutes: number
  past: boolean
  showActual: boolean
}) {
  const { t: tr } = useT()
  const [open, setOpen] = useState(false)
  const brief = briefFor(event)
  const window = riskWindow(event, minutes)
  const note = forecastNote(event, !past)
  const strong = assetMoves(event.country, true)
  const weak = assetMoves(event.country, false)
  const hedged = strong.some((move) => move.hedged)
  return (
    <li>
      <button
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        className={clsx(
          'flex w-full items-center gap-2 py-2 text-left text-sm hover:text-ink',
          past && 'opacity-60 hover:opacity-100',
        )}
      >
        <span className="num w-11 shrink-0 text-xs text-muted">{dt(event.time, 'HH:mm')}</span>
        <span className="w-9 shrink-0 text-xs font-semibold">{event.country}</span>
        <span className="w-[4.75rem] shrink-0">
          <Badge tone={impactTone(event.impact)}>{tr(event.impact)}</Badge>
        </span>
        <span className="min-w-0 flex-1 truncate">{event.title}</span>
        {showActual && <Print value={event.actual} />}
        <Print value={event.forecast} className="hidden sm:block" />
        <Print value={event.previous} className="hidden sm:block" />
        {open ? <ChevronDown size={14} className="shrink-0 text-muted" /> : <ChevronRight size={14} className="shrink-0 text-muted" />}
      </button>
      {open && (
        <div className="mb-2 ml-[4.5rem] space-y-2 rounded-xl border border-border bg-surface/60 p-3 text-xs">
          {event.details && <p className="text-muted">{event.details}</p>}
          <p className="text-ink-2">{brief.what}</p>
          {note && <p className="text-muted">{note}</p>}
          {event.forecast && (
            <div className="grid gap-2 sm:grid-cols-2">
              <p>
                <span className="font-medium text-pos">
                  {past ? tr('Above forecast') : tr('If above {forecast}', { forecast: event.forecast })}
                </span>
                <span className="block text-muted">{brief.up}</span>
                <AssetArrows moves={strong} />
              </p>
              <p>
                <span className="font-medium text-neg">
                  {past ? tr('Below forecast') : tr('If below {forecast}', { forecast: event.forecast })}
                </span>
                <span className="block text-muted">{brief.down}</span>
                <AssetArrows moves={weak} />
              </p>
              {strong.length > 0 && (
                <p className="text-muted sm:col-span-2">
                  {hedged && `${tr('* indices can flip with the rates regime.')} `}
                  {tr('Typical first reaction over 5–15 minutes, not a forecast.')}
                </p>
              )}
            </div>
          )}
          {(!event.forecast || strong.length === 0) && (
            <p className="text-muted">
              {tr('Moves:')} <span className="text-ink-2">{assetsFor(event.country)}</span>
            </p>
          )}
          {window && (
            <p className="text-warn">
              {tr('Your rule: no new {currency} trades {from}–{to}.', {
                currency: event.country,
                from: dt(window[0].toISOString(), 'HH:mm'),
                to: dt(window[1].toISOString(), 'HH:mm'),
              })}
            </p>
          )}
        </div>
      )}
    </li>
  )
}

export function NewsPage() {
  const { t: tr } = useT()
  const qc = useQueryClient()
  const { current } = useAccount()
  const { data, isLoading, error } = useQuery({ queryKey: ['news'], queryFn: api.news, refetchInterval: 5 * 60_000 })
  const settings = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const prefs = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const refresh = useMutation({
    mutationFn: api.refreshNews,
    onSuccess: (feed) => {
      qc.setQueryData(['news'], feed)
      qc.invalidateQueries({ queryKey: ['dashboard'] })
    },
  })
  const saveNotify = useMutation({
    mutationFn: (patch: { news_notify_minutes?: number; news_tray_minutes?: number }) => api.patchSettings(patch),
    onSuccess: (next) => qc.setQueryData(['settings'], next),
  })
  const switchSource = useMutation({
    mutationFn: async (value: Source) => {
      setDaysBack(0)
      qc.setQueryData(['settings'], await api.patchSettings({ news_source: value }))
      // The two feeds use different titles, so the old rows are wiped server-side
      // and the new list is fetched before the table is shown again.
      qc.setQueryData(['news'], await api.refreshNews())
    },
  })

  const [range, setRange] = useState<Range>('week')
  // The week view starts at today; this many extra past days are loaded on demand.
  const [daysBack, setDaysBack] = useState(0)
  const [impacts, setImpacts] = useState<Impact[]>([])
  const [currenciesPicked, setCurrenciesPicked] = useState<string[]>([])
  // The filters live in config.json; a click before they load must win.
  const touched = useRef(false)
  const saveFilters = (patch: { news_range?: Range; news_impacts?: Impact[]; news_currencies?: string[] }) => {
    api
      .patchPrefs(patch)
      .then((next) => qc.setQueryData(['prefs'], next))
      .catch(() => {})
  }
  useEffect(() => {
    if (touched.current || !prefs.data) return
    touched.current = true
    if (prefs.data.news_range) setRange(prefs.data.news_range)
    setImpacts((prefs.data.news_impacts ?? []).filter((i): i is Impact => (IMPACTS as string[]).includes(i)))
    const legacy = prefs.data.news_currency
    setCurrenciesPicked(prefs.data.news_currencies ?? (legacy && legacy !== 'all' ? [legacy] : []))
  }, [prefs.data])
  const pickRange = (value: Range) => {
    touched.current = true
    setRange(value)
    setDaysBack(0)
    saveFilters({ news_range: value })
  }
  const pickImpacts = (next: Impact[]) => {
    touched.current = true
    setImpacts(next)
    saveFilters({ news_impacts: next })
  }
  const toggleImpact = (impact: Impact) =>
    pickImpacts(impacts.includes(impact) ? impacts.filter((i) => i !== impact) : [...impacts, impact])
  const pickCurrencies = (next: string[]) => {
    touched.current = true
    setCurrenciesPicked(next)
    saveFilters({ news_currencies: next })
  }
  const toggleCurrency = (code: string) =>
    pickCurrencies(currenciesPicked.includes(code) ? currenciesPicked.filter((c) => c !== code) : [...currenciesPicked, code])
  const [search, setSearch] = useState('')
  const [notify, setNotify] = useState('')
  const [tray, setTray] = useState('')
  const [alertsOpen, setAlertsOpen] = useState(false)
  const [copied, setCopied] = useState(false)
  // Only the latest three finished events stay in view until this is toggled on.
  const [showAllPast, setShowAllPast] = useState(false)
  // The countdown and the past/future split follow the clock, not just a refetch.
  const [nowMs, setNowMs] = useState(() => Date.now())

  useEffect(() => {
    const id = setInterval(() => setNowMs(Date.now()), 30_000)
    return () => clearInterval(id)
  }, [])

  useEffect(() => {
    if (settings.data) {
      setNotify(String(settings.data.news_notify_minutes))
      setTray(String(settings.data.news_tray_minutes))
    }
  }, [settings.data])

  const all = useMemo(() => data?.events ?? [], [data])
  const minutes = current?.news_minutes ?? 0
  const newsSource: Source = settings.data?.news_source ?? 'forexfactory'
  const showActual = newsSource === 'tradingview'
  const alertMinutes = settings.data?.news_notify_minutes ?? 0
  const trayMinutes = settings.data?.news_tray_minutes ?? 0
  const alertsOn = alertMinutes > 0 || trayMinutes > 0
  const today = startOfDay(new Date())
  const tomorrow = new Date(today)
  tomorrow.setDate(today.getDate() + 1)
  const weekStart = startOfWeek(new Date())
  const weekEnd = new Date(weekStart)
  weekEnd.setDate(weekStart.getDate() + 7)
  const weekFrom = new Date(today)
  weekFrom.setDate(today.getDate() - daysBack)
  if (weekFrom < weekStart) weekFrom.setTime(weekStart.getTime())
  const weekFromMs = weekFrom.getTime()
  const prevDay = new Date(weekFrom)
  prevDay.setDate(weekFrom.getDate() - 1)

  const todayEvents = all.filter((event) => {
    const at = new Date(event.time)
    return at >= today && at < tomorrow
  })
  const weekEvents = all.filter((event) => {
    const at = new Date(event.time)
    return at >= weekStart && at < weekEnd
  })

  const currencies = useMemo(() => [...new Set(all.map((event) => event.country))].sort(), [all])
  const scoped = useMemo(() => {
    const q = search.trim().toLowerCase()
    return all.filter((event) => {
      const at = new Date(event.time)
      if (range === 'day' && !(at >= today && at < tomorrow)) return false
      if (range === 'week' && !(at >= weekFrom && at < weekEnd)) return false
      if (impacts.length > 0 && !impacts.includes(event.impact as Impact)) return false
      if (currenciesPicked.length > 0 && !currenciesPicked.includes(event.country)) return false
      if (q && !event.title.toLowerCase().includes(q)) return false
      return true
    })
  }, [all, range, impacts, currenciesPicked, search, today, tomorrow, weekFromMs, weekEnd])

  const groups = useMemo(() => {
    const map = new Map<string, NewsEvent[]>()
    for (const event of scoped) {
      const key = dt(event.time, 'yyyy-MM-dd')
      const list = map.get(key) ?? []
      list.push(event)
      map.set(key, list)
    }
    return [...map.entries()]
  }, [scoped])

  const pastIds = useMemo(() => recentPastIds(scoped, nowMs), [scoped, nowMs])
  const hiddenPast = scoped.filter((event) => Date.parse(event.time) < nowMs && !pastIds.has(event.id)).length
  const shownGroups = showAllPast
    ? groups
    : groups
        .map(([key, events]) => [key, events.filter((event) => Date.parse(event.time) >= nowMs || pastIds.has(event.id))] as const)
        .filter(([, events]) => events.length > 0)

  const upcomingToday = todayEvents.filter((event) => new Date(event.time).getTime() >= nowMs)
  const upcomingWeek = weekEvents.filter((event) => new Date(event.time).getTime() >= nowMs)
  const next = upcomingWeek[0] ?? all.find((event) => new Date(event.time).getTime() >= nowMs)
  const highWeek = upcomingWeek.filter((event) => event.impact === 'High').length
  const mediumWeek = upcomingWeek.filter((event) => event.impact === 'Medium').length
  const prompt = claudePrompt(upcomingWeek, current?.name ?? null, minutes)
  const copyPrompt = async () => {
    try {
      await navigator.clipboard.writeText(prompt)
      setCopied(true)
      setTimeout(() => setCopied(false), 2000)
    } catch {
      setCopied(false)
    }
  }

  const openAlerts = () => {
    setNotify(String(alertMinutes))
    setTray(String(trayMinutes))
    setAlertsOpen(true)
  }

  const saveMinutes = () => {
    const value = Math.max(0, Math.round(Number(notify) || 0))
    const trayValue = Math.max(0, Math.round(Number(tray) || 0))
    setNotify(String(value))
    setTray(String(trayValue))
    if (value === alertMinutes && trayValue === trayMinutes) {
      setAlertsOpen(false)
      return
    }
    saveNotify.mutate(
      { news_notify_minutes: value, news_tray_minutes: trayValue },
      { onSuccess: () => setAlertsOpen(false) },
    )
  }

  const turnOff = () => {
    setNotify('0')
    setTray('0')
    if (alertMinutes === 0 && trayMinutes === 0) {
      setAlertsOpen(false)
      return
    }
    saveNotify.mutate(
      { news_notify_minutes: 0, news_tray_minutes: 0 },
      { onSuccess: () => setAlertsOpen(false) },
    )
  }

  return (
    <>
      <PageHeader
        title={tr('News')}
        sub={tr('Economic calendar · week of {week} · updated {ago}', {
          week: dt(weekStart.toISOString(), 'd MMM'),
          ago: ago(data?.updated_at),
        })}
      >
        <div className="flex items-center gap-2">
          <Button variant="secondary" size="sm" onClick={copyPrompt}>
            <Copy size={14} /> {copied ? tr('Copied') : tr('Claude prompt')}
          </Button>
          <Button variant="ghost" size="sm" disabled={refresh.isPending} onClick={() => refresh.mutate()}>
            <RefreshCw size={14} className={clsx(refresh.isPending && 'animate-spin')} /> {tr('Refresh')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onClick={openAlerts}
            title={tr('News alert settings')}
            aria-label={tr('News alert settings')}
          >
            {alertsOn ? <BellRing size={14} className="text-pos" /> : <BellOff size={14} />}
            {alertMinutes > 0
              ? tr('On · {n} min', { n: alertMinutes })
              : trayMinutes > 0
                ? tr('Tray · {n} min', { n: trayMinutes })
                : tr('Alerts off')}
          </Button>
        </div>
      </PageHeader>

      <Modal open={alertsOpen} onClose={() => setAlertsOpen(false)} title={tr('News alerts')}>
        <div className="space-y-4 text-sm">
          <p className="text-muted">
            {tr(
              'Desktop alert: a notification N minutes before a high-impact event. They fire while the app runs, including from the tray, once per event.',
            )}
          </p>
          <p className="text-muted">
            {tr(
              'Tray badge: from N minutes before to N minutes after any release the tray icon turns red (high), yellow (medium) or grey (low). Hover it for the event, the actual, forecast and previous print, and the time left.',
            )}
          </p>
          <div className="grid gap-3 sm:grid-cols-2">
            <label className="block space-y-1">
              <span className="block text-xs text-muted">{tr('Desktop alert · minutes before')}</span>
              <input
                className={clsx(inputCls, 'w-24')}
                inputMode="numeric"
                value={notify}
                onChange={(e) => setNotify(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && saveMinutes()}
              />
            </label>
            <label className="block space-y-1">
              <span className="block text-xs text-muted">{tr('Tray badge · minutes either side')}</span>
              <input
                className={clsx(inputCls, 'w-24')}
                inputMode="numeric"
                value={tray}
                onChange={(e) => setTray(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && saveMinutes()}
              />
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-3">
            <Button onClick={saveMinutes} disabled={saveNotify.isPending}>
              {tr('Save')}
            </Button>
            <Button
              variant="ghost"
              onClick={turnOff}
              disabled={saveNotify.isPending || (alertMinutes === 0 && trayMinutes === 0)}
            >
              {tr('Turn off both')}
            </Button>
            <span className="text-xs text-muted">{tr('0 turns a setting off.')}</span>
          </div>
          {saveNotify.error && <ErrorBox error={saveNotify.error} />}
        </div>
      </Modal>

      {(error || refresh.error || data?.error) && <ErrorBox error={error ?? refresh.error ?? new Error(data?.error ?? '')} />}

      {next && (
        <div className="mt-4 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-surface/60 px-4 py-2.5 text-sm">
          <span className="text-[10px] font-semibold tracking-wider text-muted uppercase">{tr('Next')}</span>
          <Badge tone={impactTone(next.impact)}>{tr(next.impact)}</Badge>
          <span className="num text-xs text-muted">{dt(next.time, 'HH:mm')}</span>
          <span className="text-xs font-semibold">{next.country}</span>
          <span className="min-w-0 flex-1 truncate">{next.title}</span>
          <span className="num shrink-0 text-xs font-medium text-accent">
            {until(new Date(next.time).getTime() - nowMs, tr)}
          </span>
        </div>
      )}

      <div className="mt-4 grid gap-4 lg:grid-cols-2">
        <Card title={tr('Today')} icon={Newspaper}>
          <ul className="space-y-1 text-sm">
            {dayPlan(upcomingToday, minutes).map((line) => (
              <li key={line} className="flex gap-2">
                <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-accent" aria-hidden />
                <span>{line}</span>
              </li>
            ))}
          </ul>
          {minutes <= 0 && (
            <p className="mt-3 text-xs text-muted">
              {tr('Set a news pause on the account to get personal avoid-windows.')}
            </p>
          )}
        </Card>

        <Card
          title={tr('This week')}
          icon={Sparkles}
          action={
            <Link to="/coach" className="text-xs text-accent hover:underline">
              {tr('Ask Claude')}
            </Link>
          }
        >
          <div className="flex flex-wrap items-center gap-2 text-sm">
            <Badge tone={highWeek ? 'neg' : 'neutral'}>{tr('{n} high', { n: highWeek })}</Badge>
            <Badge tone={mediumWeek ? 'warn' : 'neutral'}>{tr('{n} medium', { n: mediumWeek })}</Badge>
          </div>
          <ul className="mt-2 space-y-1 text-sm">
            {weekPlan(upcomingWeek).map((line) => (
              <li key={line} className="flex gap-2">
                <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-accent" aria-hidden />
                <span>{line}</span>
              </li>
            ))}
          </ul>
          {minutes > 0 && (
            <p className="mt-3 text-xs text-muted">
              {tr(
                "Your account rule: no new trades within ±{minutes} min of high-impact news for the instrument's currencies.",
                { minutes },
              )}
            </p>
          )}
        </Card>
      </div>

      <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="flex rounded-xl border border-border p-0.5">
          {RANGES.map((item) => (
            <button
              key={item.key}
              onClick={() => pickRange(item.key)}
              className={clsx(
                'rounded-lg px-3 py-1.5 text-xs font-medium transition-colors',
                range === item.key ? 'bg-surface-3 text-ink' : 'text-muted hover:text-ink',
              )}
            >
              {tr(item.label)}
            </button>
          ))}
        </div>

        <div className="flex rounded-xl border border-border p-0.5" title={tr('Calendar source')}>
          {SOURCES.map((item) => (
            <button
              key={item.key}
              onClick={() => item.key !== newsSource && switchSource.mutate(item.key)}
              disabled={switchSource.isPending}
              title={tr(item.hint)}
              aria-pressed={newsSource === item.key}
              className={clsx(
                'rounded-lg px-3 py-1.5 text-xs font-medium transition-colors disabled:opacity-50',
                newsSource === item.key ? 'bg-surface-3 text-ink' : 'text-muted hover:text-ink',
              )}
            >
              {item.label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap gap-1.5">
          <button
            onClick={() => pickImpacts([])}
            aria-pressed={impacts.length === 0}
            className={clsx(
              'rounded-lg px-2.5 py-1 text-xs font-medium ring-1 transition-colors',
              impacts.length === 0 ? 'bg-accent/15 text-accent ring-accent/30' : 'text-muted ring-border hover:text-ink',
            )}
          >
            {tr('All impacts')}
          </button>
          {IMPACTS.map((item) => (
            <button
              key={item}
              onClick={() => toggleImpact(item)}
              aria-pressed={impacts.includes(item)}
              className={clsx(
                'rounded-lg px-2.5 py-1 text-xs font-medium ring-1 transition-colors',
                impacts.includes(item) ? IMPACT_CHIP[impactTone(item)] : 'text-muted ring-border hover:text-ink',
              )}
            >
              {tr(item)}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap gap-1.5" role="group" aria-label={tr('Currency')}>
          <button
            onClick={() => pickCurrencies([])}
            aria-pressed={currenciesPicked.length === 0}
            className={clsx(
              'rounded-lg px-2.5 py-1 text-xs font-medium ring-1 transition-colors',
              currenciesPicked.length === 0 ? 'bg-accent/15 text-accent ring-accent/30' : 'text-muted ring-border hover:text-ink',
            )}
          >
            {tr('All currencies')}
          </button>
          {currencies.map((code) => (
            <button
              key={code}
              onClick={() => toggleCurrency(code)}
              aria-pressed={currenciesPicked.includes(code)}
              className={clsx(
                'rounded-lg px-2.5 py-1 text-xs font-medium ring-1 transition-colors',
                currenciesPicked.includes(code) ? 'bg-accent/15 text-accent ring-accent/30' : 'text-muted ring-border hover:text-ink',
              )}
            >
              {code}
            </button>
          ))}
        </div>

        <label className="relative ml-auto min-w-48">
          <Search size={14} className="pointer-events-none absolute top-2.5 left-2.5 text-muted" aria-hidden />
          <input
            className={clsx(inputCls, 'pl-8')}
            placeholder={tr('Search events')}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            aria-label={tr('Search events')}
          />
        </label>
      </div>

      <div className="mt-3">
        {!isLoading && (showAllPast || hiddenPast > 0) && (
          <div className="mb-2 flex justify-center">
            <Button variant="ghost" size="sm" onClick={() => setShowAllPast(!showAllPast)}>
              {showAllPast ? <ChevronDown size={14} aria-hidden /> : <ChevronUp size={14} aria-hidden />}
              {showAllPast ? tr('Hide earlier events') : tr('Show {n} earlier', { n: hiddenPast })}
            </Button>
          </div>
        )}
        {!isLoading && range === 'week' && weekFrom > weekStart && (
          <div className="mb-2 flex justify-center">
            <Button variant="ghost" size="sm" onClick={() => setDaysBack(daysBack + 1)}>
              <ChevronUp size={14} aria-hidden />
              {tr('Load {day}', { day: dt(prevDay.toISOString(), 'EEE d MMM') })}
            </Button>
          </div>
        )}
        {isLoading ? (
          <Skeleton className="h-64" />
        ) : groups.length === 0 ? (
          <Empty title={tr('No events match')} icon={Newspaper}>
            {tr('Try another day, impact or currency.')}
          </Empty>
        ) : (
          <Card bodyClassName="px-5 py-3">
            <div className="hidden items-center gap-2 border-b border-border pb-1.5 text-[10px] font-semibold tracking-wider text-muted uppercase sm:flex">
              <span className="w-11 shrink-0">{tr('Time')}</span>
              <span className="w-9 shrink-0">{tr('Ccy')}</span>
              <span className="w-[4.75rem] shrink-0">{tr('Impact')}</span>
              <span className="min-w-0 flex-1">{tr('Event')}</span>
              {showActual && <span className="w-14 shrink-0 text-right sm:w-16">{tr('Actual')}</span>}
              <span className="w-16 shrink-0 text-right">{tr('Forecast')}</span>
              <span className="w-16 shrink-0 text-right">{tr('Previous')}</span>
              <span className="w-3.5 shrink-0" aria-hidden />
            </div>
            {shownGroups.map(([key, events]) => (
              <div key={key} className="border-b border-border py-1 last:border-0">
                <h3 className="pt-2 text-[11px] font-semibold tracking-wider text-muted uppercase">
                  {isToday(events[0].time) ? `${tr('Today')} · ` : ''}
                  {dt(events[0].time, 'EEEE d MMM')}
                </h3>
                <ul className="divide-y divide-border/60">
                  {events.map((event, i) => {
                    const at = new Date(event.time).getTime()
                    const showNow = at >= nowMs && i > 0 && new Date(events[i - 1].time).getTime() < nowMs
                    return (
                      <Fragment key={event.id}>
                        {showNow && <NowLine />}
                        <EventRow event={event} minutes={minutes} past={at < nowMs} showActual={showActual} />
                      </Fragment>
                    )
                  })}
                </ul>
              </div>
            ))}
          </Card>
        )}
        {switchSource.error && <ErrorBox error={switchSource.error} />}
        <p className="mt-3 text-xs text-muted">
          {newsSource === 'tradingview'
            ? tr(
                "TradingView's calendar carries the actual, forecast and previous print for each release. The last 30 days and the next two weeks are cached and refreshed while the app runs.",
              )
            : tr(
                "ForexFactory's free feed covers the current week and has no actual print. Switch to TradingView above to see actuals.",
              )}
        </p>
      </div>
    </>
  )
}
