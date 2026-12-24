import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import clsx from 'clsx'
import { Download, Plus, RefreshCw, Save, Settings as Gear, Upload, X } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { Badge, Button, Card, CopyBlock, ErrorBox, Field, inputCls, Modal, PageHeader, Spinner } from '../components/ui'
import { api } from '../lib/api'
import { ago, money } from '../lib/format'
import { useT } from '../lib/i18n'
import { remindUnjournaled, setRemindUnjournaled } from '../lib/prefs'
import { minuteOfDay, sessionClock, sessionStart } from '../lib/sessionTime'
import type { SessionDef, Settings, Tags } from '../lib/types'

/** One colour per row, in row order, so renaming a session keeps its colour. */
const SESSION_COLORS = ['#3987e5', '#a78bfa', '#2fbf71', '#ec835a']

/** Every timeframe the EA's `InpTf1..4` inputs accept, in chart order. */
const TIMEFRAMES = [
  'M1', 'M2', 'M3', 'M4', 'M5', 'M6', 'M10', 'M12', 'M15', 'M20', 'M30',
  'H1', 'H2', 'H3', 'H4', 'H6', 'H8', 'H12', 'D1', 'W1', 'MN1',
]

function InstallEa() {
  const { t } = useT()
  const install = useMutation({ mutationFn: api.installEa })
  const rows = install.data?.installed ?? []
  const compiled = rows.length > 0 && rows.every((r) => r.compile?.startsWith('Result: 0 errors'))
  return (
    <div className="space-y-1">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" onClick={() => install.mutate()} disabled={install.isPending}>
          <Download size={14} /> {t('Install EA')}
        </Button>
        <span>{t('Copies and compiles TradeJournalSync into MT5.')}</span>
      </div>
      {rows.length > 0 && (
        <p className={`text-xs ${compiled ? 'text-pos' : 'text-warn'}`}>
          {t(compiled ? 'Installed and compiled into' : 'Copied into')} {rows.map((r) => r.file).join(', ')}
          {!compiled && ` ${t('— open TradeJournalSync.mq5 in MetaEditor and press F7.')}`}
        </p>
      )}
      {install.error && <ErrorBox error={install.error} />}
    </div>
  )
}

function Mt5Card() {
  const { t } = useT()
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['status'], queryFn: api.status, refetchInterval: 10_000 })
  const { data: settings } = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const sync = useMutation({ mutationFn: (force: boolean) => api.sync(force), onSuccess: () => qc.invalidateQueries() })
  const source = useMutation({
    mutationFn: (value: Settings['mt5_source']) => api.patchSettings({ mt5_source: value }),
    onSuccess: (data) => {
      qc.setQueryData(['settings'], data)
      qc.invalidateQueries()
    },
  })
  const prefs = useMutation({
    mutationFn: (value: Partial<Settings>) => api.patchSettings(value),
    onSuccess: (data) => {
      qc.setQueryData(['settings'], data)
      qc.invalidateQueries()
    },
  })
  const [candles, setCandles] = useState({ before: 60, after: 30, days: 30 })
  useEffect(() => {
    if (settings)
      setCandles({ before: settings.mt5_candles_before, after: settings.mt5_candles_after, days: settings.mt5_sync_days })
  }, [settings])
  if (!data) return <Spinner />
  const mt5 = data.accounts.filter((a) => a.source === 'mt5')
  const mode = settings?.mt5_source ?? 'ea'
  const slots = [...(settings?.mt5_timeframes ?? []), '', '', '', ''].slice(0, 4)
  return (
    <Card title={t('MetaTrader 5 connection')}>
      <div className="space-y-4 text-sm">
        <Field
          label={t('Data source')}
          hint={t("EA reads the files TradeJournalSync writes in the terminal. Bridge reads the same data over the terminal's local pipe. Keep Both while switching.")}
        >
          <select
            className={inputCls}
            value={mode}
            onChange={(e) => source.mutate(e.target.value as Settings['mt5_source'])}
          >
            <option value="ea">{t('EA only')}</option>
            <option value="bridge">{t('Bridge only')}</option>
            <option value="both">{t('Both')}</option>
          </select>
        </Field>
        {mode !== 'bridge' && (
          <div>
            <div className="text-xs text-muted">{t('EA export folder')}</div>
            <div className="mt-0.5 flex items-center gap-2 break-all text-ink-2">
              {data.mt5_folder ?? t('MT5 for Mac not found')}
              {data.mt5_folder && <Badge tone={data.mt5_folder_exists ? 'pos' : 'warn'}>{t(data.mt5_folder_exists ? 'found' : 'not created yet')}</Badge>}
            </div>
          </div>
        )}
        {mode !== 'ea' && (
          <div>
            <div className="text-xs text-muted">{t('Bridge folder')}</div>
            <div className="mt-0.5 flex items-center gap-2 break-all text-ink-2">
              {data.mt5_bridge_folder}
              <Badge tone={data.bridge?.running ? 'pos' : 'warn'}>
                {t(
                  data.bridge?.supported === false
                    ? 'Windows only'
                    : data.bridge?.running
                      ? 'connected'
                      : 'waiting for terminal',
                )}
              </Badge>
            </div>
            {data.bridge?.message && <p className="mt-1 text-xs text-muted">{data.bridge.message}</p>}
          </div>
        )}
        {mode !== 'ea' && (
          <div className="space-y-3 rounded-lg border border-border p-3">
            <div>
              <div className="mb-1 text-xs font-medium text-muted">{t('Bridge charts')}</div>
              <div className="grid gap-3 sm:grid-cols-4">
                {slots.map((tf, i) => (
                  <Field key={i} label={t('Chart {n}', { n: i + 1 })}>
                    <select
                      className={inputCls}
                      value={tf}
                      onChange={(e) => {
                        const next = slots.slice()
                        next[i] = e.target.value
                        prefs.mutate({ mt5_timeframes: next })
                      }}
                    >
                      <option value="">{t('None')}</option>
                      {TIMEFRAMES.map((name) => (
                        <option key={name} value={name}>
                          {name}
                        </option>
                      ))}
                    </select>
                  </Field>
                ))}
              </div>
              <p className="mt-1 text-xs text-muted">
                {t("The EA follows its own InpTf1..4 and candle counts: pick the same timeframe twice to export fewer. Full rebuild re-exports the bridge's charts with these settings; the EA fills in after-exit candles as those bars close.")}
              </p>
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={t('Candles before the entry')} hint={t('Saved when the field loses focus.')}>
                <input
                  type="number"
                  min={1}
                  max={1000}
                  className={inputCls}
                  value={candles.before}
                  onChange={(e) => setCandles({ ...candles, before: Number(e.target.value) })}
                  onBlur={(e) => prefs.mutate({ mt5_candles_before: Number(e.target.value) })}
                />
              </Field>
              <Field label={t('Candles after the exit')} hint={t('Saved when the field loses focus.')}>
                <input
                  type="number"
                  min={0}
                  max={1000}
                  className={inputCls}
                  value={candles.after}
                  onChange={(e) => setCandles({ ...candles, after: Number(e.target.value) })}
                  onBlur={(e) => prefs.mutate({ mt5_candles_after: Number(e.target.value) })}
                />
              </Field>
            </div>
            <Field
              label={t('History depth (days)')}
              hint={t('Charts and MFE/MAE for trades closed in the last N days; 0 = all history. Trades are always imported in full.')}
            >
              <input
                type="number"
                min={0}
                max={3650}
                className={inputCls}
                value={candles.days}
                onChange={(e) => setCandles({ ...candles, days: Number(e.target.value) })}
                onBlur={(e) => prefs.mutate({ mt5_sync_days: Number(e.target.value) })}
              />
            </Field>
          </div>
        )}
        {mt5.length > 0 ? (
          <ul className="divide-y divide-border rounded-lg border border-border">
            {mt5.map((a) => (
              <li key={a.id} className="flex flex-wrap items-center justify-between gap-2 p-3">
                <div>
                  <div className="font-medium">{a.name}</div>
                  <div className="text-xs text-muted">
                    {a.server} · {a.trade_mode ?? t('account')} · {a.margin_mode}
                  </div>
                </div>
                <div className="text-right text-xs text-muted">
                  <div className="num text-sm text-ink">
                    {money(a.balance, { sign: false })} {a.currency}
                  </div>
                  {t('EA seen {seen} · synced {synced}', { seen: ago(a.ea_seen_at), synced: ago(a.last_sync_at) })}
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <div className="rounded-lg border border-warn/40 bg-warn/10 p-3 text-warn">{t('No MT5 account has reported yet.')}</div>
        )}
        {data.last_sync?.message && <p className="text-xs text-muted">{data.last_sync.message}</p>}
        <div className="flex gap-2">
          <Button onClick={() => sync.mutate(false)} disabled={sync.isPending}>
            <RefreshCw size={14} className={sync.isPending ? 'animate-spin' : undefined} /> {t('Sync now')}
          </Button>
          <Button variant="ghost" onClick={() => sync.mutate(true)} disabled={sync.isPending}>
            {t('Full rebuild')}
          </Button>
        </div>
        {mode !== 'bridge' && (
          <details className="text-ink-2">
            <summary className="cursor-pointer text-sm text-accent">{t('Set up the EA')}</summary>
            <ol className="mt-2 list-decimal space-y-1.5 pl-5 text-sm">
              <li>
                <InstallEa />
              </li>
              <li>{t("In MT5: Navigator › Expert Advisors › TradeJournal › TradeJournalSync (right-click › Refresh if it's missing).")}</li>
              <li>{t('Drag it onto any one chart and press OK. It only reads history and never trades, so Algo Trading can stay off.')}</li>
              <li>{t('Keep that chart open. New fills arrive here within seconds; your full history is imported on first run.')}</li>
            </ol>
          </details>
        )}
      </div>
    </Card>
  )
}

function ClaudeCard() {
  const { t } = useT()
  const { data } = useQuery({ queryKey: ['mcp-config'], queryFn: api.mcpConfig })
  if (!data) return null
  return (
    <Card title={t('Connect Claude (MCP)')}>
      <div className="space-y-3 text-sm text-ink-2">
        <div>
          <div className="mb-1 text-xs text-muted">{t('Claude Code — run once in a terminal:')}</div>
          <CopyBlock text={data.claude_code} />
        </div>
        <div>
          <div className="mb-1 text-xs text-muted">
            {t('Claude Desktop — add to')} <code>{data.claude_desktop_config_path}</code>{t(', then restart Claude:')}
          </div>
          <CopyBlock text={JSON.stringify(data.claude_desktop, null, 2)} />
        </div>
        <p className="text-xs text-muted">
          {t('Prompts: {list}. Dictate trades by voice in Claude Desktop, or with macOS dictation (press Fn twice).', { list: data.prompts.join(', ') })}
        </p>
      </div>
    </Card>
  )
}

function SessionsEditor({
  value,
  onChange,
  displayTimezone,
  zones,
}: {
  value: SessionDef[]
  onChange: (v: SessionDef[]) => void
  displayTimezone: string
  zones: string[]
}) {
  const { t } = useT()
  // -1 is a new session that only joins the list when Apply is pressed.
  const [editing, setEditing] = useState<number | null>(null)
  const [draft, setDraft] = useState<SessionDef | null>(null)

  const open = (i: number) => {
    setEditing(i)
    setDraft({ ...value[i] })
  }
  const add = () => {
    setEditing(-1)
    setDraft({ name: t('New session'), start: 0, end: 1, timezone: displayTimezone || 'UTC' })
  }
  const close = () => {
    setEditing(null)
    setDraft(null)
  }
  const apply = () => {
    if (!draft || editing === null || !draft.name.trim() || !draft.timezone) return
    const next = { ...draft, name: draft.name.trim() }
    onChange(editing < 0 ? [...value, next] : value.map((s, i) => (i === editing ? next : s)))
    close()
  }
  const remove = () => {
    if (editing === null || editing < 0) return
    onChange(value.filter((_, i) => i !== editing))
    close()
  }
  const zoneOptions = draft && !zones.includes(draft.timezone) ? [draft.timezone, ...zones] : zones

  // Each row is a 24-hour track in the display zone. A session owns an hour when
  // it opened last, matching the backend; the hours it loses stay hatched.
  // shortcut: ownership here compares the opening instants that start "today",
  // upgrade if a journal needs wrapping sessions to fight over the same hour.
  const tracks = useMemo(() => {
    const base = new Date()
    const spans = value.map((s) => {
      const from = minuteOfDay(sessionStart(s.timezone, s.start, base), displayTimezone)
      let to = minuteOfDay(sessionStart(s.timezone, s.end, base), displayTimezone)
      if (to === 0 && from > 0) to = 1440
      const opened = sessionStart(s.timezone, s.start, base).getTime()
      return { from, to, opened, ranges: to > from ? [[from, to]] : [[from, 1440], [0, to]] }
    })
    const owner = new Array<number>(1440).fill(-1)
    spans.forEach((s, i) => {
      for (const [a, b] of s.ranges)
        for (let m = a; m < b; m++) if (owner[m] < 0 || s.opened > spans[owner[m]].opened) owner[m] = i
    })
    return spans.map((s, i) => {
      const pieces: { left: number; width: number; owned: boolean }[] = []
      for (const [a, b] of s.ranges)
        for (let m = a; m < b; m++) {
          const owned = owner[m] === i
          const last = pieces[pieces.length - 1]
          if (last && last.owned === owned) last.width++
          else pieces.push({ left: m, width: 1, owned })
        }
      return pieces
    })
  }, [value, displayTimezone])

  return (
    <div className="space-y-2">
      {value.length > 0 && (
        <div className="flex items-center gap-2 px-3 text-[10px] text-muted">
          <span className="w-20 shrink-0 sm:w-28" />
          <div className="relative h-3 min-w-6 flex-1">
            {[0, 6, 12, 18, 24].map((h) => (
              <span
                key={h}
                className="absolute top-0"
                style={{
                  left: `${(h / 24) * 100}%`,
                  transform: h === 0 ? undefined : h === 24 ? 'translateX(-100%)' : 'translateX(-50%)',
                }}
              >
                {String(h).padStart(2, '0')}
              </span>
            ))}
          </div>
          <span className="w-11 shrink-0 sm:w-14" />
          <span className="w-11 shrink-0 sm:w-14" />
          <span className="w-[26px] shrink-0" />
        </div>
      )}
      {value.map((s, i) => (
        <div key={i} className="flex items-center gap-2 rounded-xl border border-border bg-surface-2 px-3 py-1.5">
          <span className="w-20 shrink-0 truncate text-sm sm:w-28">{s.name}</span>
          <span className="relative h-1.5 min-w-6 flex-1 overflow-hidden rounded-full bg-surface-3">
            {tracks[i].map((p) => {
              const color = SESSION_COLORS[i % SESSION_COLORS.length]
              return (
                <span
                  key={p.left}
                  className="absolute inset-y-0"
                  style={{
                    left: `${(p.left / 1440) * 100}%`,
                    width: `${(p.width / 1440) * 100}%`,
                    background: p.owned ? color : undefined,
                    backgroundImage: p.owned
                      ? undefined
                      : `repeating-linear-gradient(45deg, ${color} 0 2px, transparent 2px 4px)`,
                    opacity: p.owned ? 1 : 0.45,
                  }}
                />
              )
            })}
          </span>
          <span className="num w-11 shrink-0 text-right text-sm text-ink-2 sm:w-14">{sessionClock(s.timezone, s.start, displayTimezone)}</span>
          <span className="num w-11 shrink-0 text-right text-sm text-ink-2 sm:w-14">{sessionClock(s.timezone, s.end, displayTimezone)}</span>
          <button
            type="button"
            aria-label={t('Edit session')}
            onClick={() => open(i)}
            className="shrink-0 rounded-lg p-1.5 text-muted hover:bg-surface-3 hover:text-ink"
          >
            <Gear size={14} />
          </button>
        </div>
      ))}
      <Button size="sm" onClick={add}>
        <Plus size={14} /> {t('Add Session')}
      </Button>
      <p className="text-xs text-muted">
        {t('Times are shown in {zone}. Each market follows its own daylight saving. Changes apply to trades synced from now on; use Full rebuild to reclassify history.', { zone: displayTimezone })}
      </p>
      <Modal open={editing !== null} onClose={close} title={t('Session Settings')}>
        {draft && (
          <div className="space-y-3">
            <Field label={t('Label')}>
              <input className={inputCls} value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
            </Field>
            <div className="grid grid-cols-2 gap-3">
              <Field label={t('Start time')}>
                <input
                  type="number"
                  min={0}
                  max={23}
                  className={inputCls}
                  value={draft.start}
                  onChange={(e) => setDraft({ ...draft, start: Number(e.target.value) })}
                />
              </Field>
              <Field label={t('End time')}>
                <input
                  type="number"
                  min={0}
                  max={23}
                  className={inputCls}
                  value={draft.end}
                  onChange={(e) => setDraft({ ...draft, end: Number(e.target.value) })}
                />
              </Field>
            </div>
            <Field label={t('Timezone')} hint={t('Start and end are wall-clock hours in this zone.')}>
              <select
                className={inputCls}
                value={draft.timezone}
                onChange={(e) => setDraft({ ...draft, timezone: e.target.value })}
              >
                {zoneOptions.map((z) => (
                  <option key={z} value={z}>
                    {z}
                  </option>
                ))}
              </select>
            </Field>
            <div className="flex items-center justify-between gap-2 pt-1">
              {editing !== null && editing >= 0 ? (
                <Button variant="danger" onClick={remove}>
                  {t('Delete')}
                </Button>
              ) : (
                <span />
              )}
              <div className="flex gap-2">
                <Button onClick={close}>{t('Cancel')}</Button>
                <Button variant="primary" onClick={apply} disabled={!draft.name.trim() || !draft.timezone}>
                  {t('Apply')}
                </Button>
              </div>
            </div>
          </div>
        )}
      </Modal>
    </div>
  )
}

function SessionsCard({ settings }: { settings: Settings }) {
  const { t } = useT()
  const qc = useQueryClient()
  const { data: zones } = useQuery({ queryKey: ['timezones'], queryFn: api.timezones, staleTime: Infinity })
  const [sessions, setSessions] = useState(settings.sessions)
  useEffect(() => setSessions(settings.sessions), [settings.sessions])
  const save = useMutation({
    mutationFn: () => api.patchSettings({ sessions }),
    onSuccess: (data) => {
      qc.setQueryData(['settings'], data)
      qc.invalidateQueries()
    },
  })
  return (
    <Card
      title={t('Sessions')}
      action={
        <Button size="sm" variant="primary" onClick={() => save.mutate()} disabled={save.isPending}>
          {t('Save')}
        </Button>
      }
    >
      <div className="space-y-4">
        <SessionsEditor
          value={sessions}
          onChange={setSessions}
          displayTimezone={settings.display_timezone}
          zones={zones ?? [settings.display_timezone]}
        />
        {save.error && <ErrorBox error={save.error} />}
        {save.isSuccess && <p className="text-xs text-pos">{t('Saved')}</p>}
      </div>
    </Card>
  )
}

function ratesText(rates: Record<string, number>): string {
  return Object.entries(rates ?? {})
    .map(([code, rate]) => `${code}=${rate}`)
    .join('\n')
}

function parseRates(text: string): Record<string, number> {
  return Object.fromEntries(
    text
      .split('\n')
      .map((line) => line.split(/[=:\s]+/).filter(Boolean))
      .filter((parts) => parts.length >= 2 && Number(parts[1]) > 0)
      .map(([code, rate]) => [code.toUpperCase(), Number(rate)]),
  )
}

function GeneralCard({ settings }: { settings: Settings }) {
  const { t, preference, setLanguage } = useT()
  const qc = useQueryClient()
  const [s, setS] = useState(settings)
  const [rates, setRates] = useState(() => ratesText(settings.fx_rates))
  useEffect(() => {
    setS(settings)
    setRates(ratesText(settings.fx_rates))
  }, [settings])
  const { data: zones } = useQuery({ queryKey: ['timezones'], queryFn: api.timezones, staleTime: Infinity })
  const save = useMutation({
    mutationFn: () => api.patchSettings({ ...s, fx_rates: parseRates(rates) }),
    onSuccess: (data) => {
      qc.setQueryData(['settings'], data)
      qc.invalidateQueries()
    },
  })
  return (
    <Card
      title={t('General')}
      action={
        <Button size="sm" variant="primary" onClick={() => save.mutate()} disabled={save.isPending}>
          {t('Save')}
        </Button>
      }
    >
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t('Interface language')}>
            <select
              className={inputCls}
              value={preference ?? 'en'}
              onChange={(e) => setLanguage(e.target.value as 'en' | 'ru')}
            >
              <option value="en">English</option>
              <option value="ru">Русский</option>
            </select>
          </Field>
          <Field label={t('Display timezone')}>
            <select className={inputCls} value={s.display_timezone} onChange={(e) => setS({ ...s, display_timezone: e.target.value })}>
              {(zones ?? [s.display_timezone]).map((z) => (
                <option key={z}>{z}</option>
              ))}
            </select>
          </Field>
          <Field label={t('Broker server time')} hint={t('Auto handles New York-close brokers (UTC+2/+3) across daylight saving.')}>
            <select className={inputCls} value={s.broker_time_mode} onChange={(e) => setS({ ...s, broker_time_mode: e.target.value as Settings['broker_time_mode'] })}>
              <option value="auto">{t('Auto')}</option>
              <option value="fixed">{t('Fixed offset')}</option>
            </select>
          </Field>
          <Field label={t('Revenge window (minutes)')} hint={t('A trade opened this soon after a losing close is flagged.')}>
            <input type="number" className={inputCls} value={s.revenge_minutes} onChange={(e) => setS({ ...s, revenge_minutes: Number(e.target.value) })} />
          </Field>
          <Field label={t('Max trades per day')} hint={t('Trades beyond this count as overtrading; reaching it shows a stop banner on the dashboard.')}>
            <input type="number" className={inputCls} value={s.max_trades_per_day} onChange={(e) => setS({ ...s, max_trades_per_day: Number(e.target.value) })} />
          </Field>
          <Field label={t('Max daily loss (%)')} hint={t('A loss of this share of the account balance shows a stop banner on the dashboard. 0 turns it off.')}>
            <input type="number" className={inputCls} value={s.max_daily_loss_pct} onChange={(e) => setS({ ...s, max_daily_loss_pct: Number(e.target.value) })} />
          </Field>
          <Field label={t('Weekly profit goal (%)')} hint={t("Share of the balance before this week's trading. 0 turns it off.")}>
            <input type="number" className={inputCls} value={s.weekly_goal_pct} onChange={(e) => setS({ ...s, weekly_goal_pct: Number(e.target.value) })} />
          </Field>
          <Field label={t('Weekly trade goal')} hint={t('Closed trades this week. 0 turns it off.')}>
            <input type="number" className={inputCls} value={s.weekly_trade_goal} onChange={(e) => setS({ ...s, weekly_trade_goal: Number(e.target.value) })} />
          </Field>
          <Field label={t('Minimum average R')} hint={t("The week's average R multiple to aim for. 0 turns it off.")}>
            <input type="number" step="any" className={inputCls} value={s.weekly_min_avg_r} onChange={(e) => setS({ ...s, weekly_min_avg_r: Number(e.target.value) })} />
          </Field>
          <Field label={t('Early-exit threshold (%)')} hint={t('Winners that keep less than this share of their best open profit.')}>
            <input type="number" className={inputCls} value={Math.round(s.early_exit_capture * 100)} onChange={(e) => setS({ ...s, early_exit_capture: Number(e.target.value) / 100 })} />
          </Field>
        </div>
        <Field
          label={t('Exchange rates to the main currency')}
          hint={t('One per line: EUR=1.08. Accounts in a currency without a rate stay out of the all-accounts total.')}
        >
          <textarea
            className={inputCls}
            rows={3}
            value={rates}
            onChange={(e) => setRates(e.target.value)}
            placeholder={'EUR=1.08\nGBP=1.27'}
          />
        </Field>
        <Field label={t('My trading rules')} hint={t('Claude checks your behaviour against these in every review.')}>
          <textarea className={inputCls} rows={6} value={s.trading_rules} onChange={(e) => setS({ ...s, trading_rules: e.target.value })} placeholder={t('1. Risk max 1% per trade\n2. Always use a stop-loss…')} />
        </Field>
        <label className="flex items-center gap-2 text-sm text-ink-2">
          <input
            type="checkbox"
            className="size-4 accent-accent"
            defaultChecked={remindUnjournaled()}
            onChange={(e) => setRemindUnjournaled(e.target.checked)}
          />
          {t('Remind me about closed trades that have no journal entry')}
        </label>
        {save.error && <ErrorBox error={save.error} />}
        {save.isSuccess && <p className="text-xs text-pos">{t('Saved')}</p>}
      </div>
    </Card>
  )
}

function TagsCard({ tags }: { tags: Tags }) {
  const { t } = useT()
  const qc = useQueryClient()
  const save = useMutation({
    mutationFn: ({ category, names }: { category: string; names: string[] }) => api.putTags(category, names),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['tags'] }),
  })
  const categories = [
    { key: 'setup', title: 'Setups' },
    { key: 'emotion', title: 'Emotions' },
    { key: 'mistake', title: 'Mistakes' },
  ] as const
  return (
    <div className="space-y-4">
      {categories.map(({ key, title }) => (
        <Card key={key} title={t(title)}>
          <TagList label={t(title)} names={tags[key]} onSave={(names) => save.mutate({ category: key, names })} />
        </Card>
      ))}
      <p className="px-1 text-xs text-muted">
        {t("New tags you type on a trade (or Claude adds) are added here automatically. Removing a tag doesn't change past trades.")}
      </p>
    </div>
  )
}

function TagList({ label, names, onSave }: { label: string; names: string[]; onSave: (n: string[]) => void }) {
  const { t } = useT()
  const [draft, setDraft] = useState('')
  return (
    <div className="flex flex-wrap gap-1.5">
      {names.map((n) => (
        <span key={n} className="inline-flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs text-ink-2">
          {n}
          <button type="button" aria-label={t('Remove {name}', { name: n })} onClick={() => onSave(names.filter((x) => x !== n))} className="text-muted hover:text-neg">
            <X size={11} />
          </button>
        </span>
      ))}
      <input
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && draft.trim()) {
            e.preventDefault()
            onSave([...names, draft.trim()])
            setDraft('')
          }
        }}
        placeholder={t('Add + Enter')}
        aria-label={t('Add {label}', { label })}
        className="w-28 rounded-md border border-dashed border-border bg-transparent px-2 py-1 text-xs text-ink placeholder:text-muted focus:outline-none"
      />
    </div>
  )
}

function DataCard() {
  const { t } = useT()
  const qc = useQueryClient()
  const backup = useMutation({ mutationFn: api.backup })
  const importCsv = useMutation({
    mutationFn: api.importTrades,
    onSuccess: () => qc.invalidateQueries(),
  })
  return (
    <Card title={t('Data')}>
      <div className="space-y-2 text-sm text-ink-2">
        <p>
          {t('A copy of the journal is written to')} <code>data/backups</code>{' '}
          {t('on every start, one per day, and the last seven are kept.')}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={() => backup.mutate()} disabled={backup.isPending}>
            <Save size={14} /> {t(backup.isPending ? 'Saving…' : 'Back up now')}
          </Button>
          {backup.data && <span className="break-all text-xs text-pos">{backup.data.file}</span>}
        </div>
        {backup.error && <ErrorBox error={backup.error} />}
        <p>{t('Every closed trade, or the per-instrument report, as a CSV file for Excel or another journal.')}</p>
        <div className="flex flex-wrap items-center gap-2">
          <a
            href="/api/export/trades.csv"
            download
            className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 text-sm font-medium text-ink transition-colors hover:bg-surface-3"
          >
            <Download size={14} /> {t('Trades CSV')}
          </a>
          <a
            href="/api/export/report.csv"
            download
            className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 text-sm font-medium text-ink transition-colors hover:bg-surface-3"
          >
            <Download size={14} /> {t('Report CSV')}
          </a>
        </div>
        <div className="space-y-2 border-t border-border pt-3">
          <p>
            {t("Import trades from another broker's CSV. They become manual trades, so they can be edited later; rows already in the journal are skipped.")}
          </p>
          <label className="relative inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 py-2 text-sm font-medium text-ink transition-colors hover:bg-surface-3">
            <Upload size={14} /> {t(importCsv.isPending ? 'Importing…' : 'Import CSV')}
            <input
              type="file"
              accept=".csv,text/csv"
              className="sr-only"
              disabled={importCsv.isPending}
              onChange={(e) => {
                const file = e.target.files?.[0]
                e.target.value = ''
                if (file) importCsv.mutate(file)
              }}
            />
          </label>
          {importCsv.data && (
            <p className="text-xs text-pos">
              {t('Imported {imported}, skipped {skipped}.', { imported: importCsv.data.imported, skipped: importCsv.data.skipped })}
            </p>
          )}
          {importCsv.data && importCsv.data.errors.length > 0 && (
            <ul className="list-disc pl-5 text-xs text-warn">
              {importCsv.data.errors.map((err) => (
                <li key={err}>{err}</li>
              ))}
            </ul>
          )}
          {importCsv.error && <ErrorBox error={importCsv.error} />}
        </div>
      </div>
    </Card>
  )
}

const SECTIONS = [
  { id: 'general', label: 'General' },
  { id: 'mt5', label: 'MetaTrader 5' },
  { id: 'tags', label: 'Tag lists' },
  { id: 'data', label: 'Data' },
  { id: 'claude', label: 'Claude (MCP)' },
] as const

type SectionId = (typeof SECTIONS)[number]['id']

export function SettingsPage() {
  const { t } = useT()
  const { data: settings, error } = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const { data: tags } = useQuery({ queryKey: ['tags'], queryFn: api.tags })
  const [active, setActive] = useState<SectionId>('general')
  return (
    <>
      <PageHeader title={t('Settings')} />
      {error && <ErrorBox error={error} />}
      <div className="grid gap-4 lg:grid-cols-[190px_minmax(0,1fr)] lg:items-start">
        <nav
          aria-label={t('Settings sections')}
          className="flex gap-1 overflow-x-auto pb-1 lg:sticky lg:top-4 lg:flex-col lg:overflow-visible lg:pb-0"
        >
          {SECTIONS.map((section) => (
            <button
              key={section.id}
              type="button"
              onClick={() => setActive(section.id)}
              aria-current={active === section.id ? 'true' : undefined}
              className={clsx(
                'shrink-0 rounded-xl px-3 py-2 text-left text-sm font-medium transition-colors',
                active === section.id ? 'bg-surface-3/80 text-ink' : 'text-ink-2 hover:bg-surface-2/70 hover:text-ink',
              )}
            >
              {t(section.label)}
            </button>
          ))}
        </nav>
        {/* Kept mounted so unsaved General edits survive switching sections. */}
        <div className="min-w-0">
          <div hidden={active !== 'general'} className="space-y-4">
            {settings ? <GeneralCard settings={settings} /> : <Spinner />}
            {settings && <SessionsCard settings={settings} />}
          </div>
          <div hidden={active !== 'mt5'}>
            <Mt5Card />
          </div>
          <div hidden={active !== 'tags'}>{tags && <TagsCard tags={tags} />}</div>
          <div hidden={active !== 'data'}>
            <DataCard />
          </div>
          <div hidden={active !== 'claude'}>
            <ClaudeCard />
          </div>
        </div>
      </div>
    </>
  )
}
