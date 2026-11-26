import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, RefreshCw, Save, Upload, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Badge, Button, Card, CopyBlock, ErrorBox, Field, inputCls, PageHeader, Spinner } from '../components/ui'
import { api } from '../lib/api'
import { ago, money } from '../lib/format'
import type { SessionDef, Settings, Tags } from '../lib/types'

function InstallEa() {
  const install = useMutation({ mutationFn: api.installEa })
  const rows = install.data?.installed ?? []
  const compiled = rows.length > 0 && rows.every((r) => r.compile?.startsWith('Result: 0 errors'))
  return (
    <div className="space-y-1">
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" onClick={() => install.mutate()} disabled={install.isPending}>
          <Download size={14} /> Install EA
        </Button>
        <span>Copies and compiles TradeJournalSync into MT5.</span>
      </div>
      {rows.length > 0 && (
        <p className={`text-xs ${compiled ? 'text-pos' : 'text-warn'}`}>
          {compiled ? 'Installed and compiled into' : 'Copied into'} {rows.map((r) => r.file).join(', ')}
          {!compiled && ' — open TradeJournalSync.mq5 in MetaEditor and press F7.'}
        </p>
      )}
      {install.error && <ErrorBox error={install.error} />}
    </div>
  )
}

function Mt5Card() {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['status'], queryFn: api.status, refetchInterval: 10_000 })
  const sync = useMutation({ mutationFn: (force: boolean) => api.sync(force), onSuccess: () => qc.invalidateQueries() })
  if (!data) return <Spinner />
  const mt5 = data.accounts.filter((a) => a.source === 'mt5')
  return (
    <Card title="MetaTrader 5 connection">
      <div className="space-y-4 text-sm">
        <div>
          <div className="text-xs text-muted">Export folder</div>
          <div className="mt-0.5 flex items-center gap-2 break-all text-ink-2">
            {data.mt5_folder ?? 'MT5 for Mac not found'}
            {data.mt5_folder && <Badge tone={data.mt5_folder_exists ? 'pos' : 'warn'}>{data.mt5_folder_exists ? 'found' : 'not created yet'}</Badge>}
          </div>
        </div>
        {mt5.length > 0 ? (
          <ul className="divide-y divide-border rounded-lg border border-border">
            {mt5.map((a) => (
              <li key={a.id} className="flex flex-wrap items-center justify-between gap-2 p-3">
                <div>
                  <div className="font-medium">{a.name}</div>
                  <div className="text-xs text-muted">
                    {a.server} · {a.trade_mode ?? 'account'} · {a.margin_mode}
                  </div>
                </div>
                <div className="text-right text-xs text-muted">
                  <div className="num text-sm text-ink">
                    {money(a.balance, { sign: false })} {a.currency}
                  </div>
                  EA seen {ago(a.ea_seen_at)} · synced {ago(a.last_sync_at)}
                </div>
              </li>
            ))}
          </ul>
        ) : (
          <div className="rounded-lg border border-warn/40 bg-warn/10 p-3 text-warn">No MT5 account has reported yet.</div>
        )}
        {data.last_sync?.message && <p className="text-xs text-muted">{data.last_sync.message}</p>}
        <div className="flex gap-2">
          <Button onClick={() => sync.mutate(false)} disabled={sync.isPending}>
            <RefreshCw size={14} className={sync.isPending ? 'animate-spin' : undefined} /> Sync now
          </Button>
          <Button variant="ghost" onClick={() => sync.mutate(true)} disabled={sync.isPending}>
            Full rebuild
          </Button>
        </div>
        <details className="text-ink-2">
          <summary className="cursor-pointer text-sm text-accent">Set up the EA</summary>
          <ol className="mt-2 list-decimal space-y-1.5 pl-5 text-sm">
            <li>
              <InstallEa />
            </li>
            <li>In MT5: Navigator › Expert Advisors › TradeJournal › TradeJournalSync (right-click › Refresh if it's missing).</li>
            <li>Drag it onto any one chart and press OK. It only reads history and never trades, so Algo Trading can stay off.</li>
            <li>Keep that chart open. New fills arrive here within seconds; your full history is imported on first run.</li>
          </ol>
        </details>
      </div>
    </Card>
  )
}

function ClaudeCard() {
  const { data } = useQuery({ queryKey: ['mcp-config'], queryFn: api.mcpConfig })
  if (!data) return null
  return (
    <Card title="Connect Claude (MCP)">
      <div className="space-y-3 text-sm text-ink-2">
        <div>
          <div className="mb-1 text-xs text-muted">Claude Code — run once in a terminal:</div>
          <CopyBlock text={data.claude_code} />
        </div>
        <div>
          <div className="mb-1 text-xs text-muted">
            Claude Desktop — add to <code>{data.claude_desktop_config_path}</code> (or run <code>uv run tj mcp-config --write-desktop</code>), then restart Claude:
          </div>
          <CopyBlock text={JSON.stringify(data.claude_desktop, null, 2)} />
        </div>
        <p className="text-xs text-muted">Prompts: {data.prompts.join(', ')}. Dictate trades by voice in Claude Desktop, or with macOS dictation (press Fn twice).</p>
      </div>
    </Card>
  )
}

function SessionsEditor({ value, onChange }: { value: SessionDef[]; onChange: (v: SessionDef[]) => void }) {
  const set = (i: number, patch: Partial<SessionDef>) => onChange(value.map((s, n) => (n === i ? { ...s, ...patch } : s)))
  return (
    <div className="space-y-2">
      {value.map((s, i) => (
        <div key={i} className="grid grid-cols-[1fr_80px_80px] gap-2">
          <input aria-label="Session name" className={inputCls} value={s.name} onChange={(e) => set(i, { name: e.target.value })} />
          <input aria-label="Start hour UTC" type="number" min={0} max={23} className={inputCls} value={s.start} onChange={(e) => set(i, { start: Number(e.target.value) })} />
          <input aria-label="End hour UTC" type="number" min={0} max={24} className={inputCls} value={s.end} onChange={(e) => set(i, { end: Number(e.target.value) })} />
        </div>
      ))}
      <p className="text-xs text-muted">Name · start hour · end hour, in UTC. A range can wrap past midnight (21 → 7). Applies to trades synced from now on; use Full rebuild to reclassify history.</p>
    </div>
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

function PreferencesCard({ settings }: { settings: Settings }) {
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
      title="Preferences"
      action={
        <Button size="sm" variant="primary" onClick={() => save.mutate()} disabled={save.isPending}>
          Save
        </Button>
      }
    >
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Display timezone">
            <select className={inputCls} value={s.display_timezone} onChange={(e) => setS({ ...s, display_timezone: e.target.value })}>
              {(zones ?? [s.display_timezone]).map((z) => (
                <option key={z}>{z}</option>
              ))}
            </select>
          </Field>
          <Field label="Broker server time" hint="Auto handles New York-close brokers (UTC+2/+3) across daylight saving.">
            <select className={inputCls} value={s.broker_time_mode} onChange={(e) => setS({ ...s, broker_time_mode: e.target.value as Settings['broker_time_mode'] })}>
              <option value="auto">Auto</option>
              <option value="fixed">Fixed offset</option>
            </select>
          </Field>
          <Field label="Revenge window (minutes)" hint="A trade opened this soon after a losing close is flagged.">
            <input type="number" className={inputCls} value={s.revenge_minutes} onChange={(e) => setS({ ...s, revenge_minutes: Number(e.target.value) })} />
          </Field>
          <Field label="Max trades per day" hint="Trades beyond this count as overtrading; reaching it shows a stop banner on the dashboard.">
            <input type="number" className={inputCls} value={s.max_trades_per_day} onChange={(e) => setS({ ...s, max_trades_per_day: Number(e.target.value) })} />
          </Field>
          <Field label="Max daily loss (%)" hint="A loss of this share of the account balance shows a stop banner on the dashboard. 0 turns it off.">
            <input type="number" className={inputCls} value={s.max_daily_loss_pct} onChange={(e) => setS({ ...s, max_daily_loss_pct: Number(e.target.value) })} />
          </Field>
          <Field label="Weekly profit goal (%)" hint="Share of the balance before this week's trading. 0 turns it off.">
            <input type="number" className={inputCls} value={s.weekly_goal_pct} onChange={(e) => setS({ ...s, weekly_goal_pct: Number(e.target.value) })} />
          </Field>
          <Field label="Weekly trade goal" hint="Closed trades this week. 0 turns it off.">
            <input type="number" className={inputCls} value={s.weekly_trade_goal} onChange={(e) => setS({ ...s, weekly_trade_goal: Number(e.target.value) })} />
          </Field>
          <Field label="Minimum average R" hint="The week's average R multiple to aim for. 0 turns it off.">
            <input type="number" step="any" className={inputCls} value={s.weekly_min_avg_r} onChange={(e) => setS({ ...s, weekly_min_avg_r: Number(e.target.value) })} />
          </Field>
          <Field label="Early-exit threshold (%)" hint="Winners that keep less than this share of their best open profit.">
            <input type="number" className={inputCls} value={Math.round(s.early_exit_capture * 100)} onChange={(e) => setS({ ...s, early_exit_capture: Number(e.target.value) / 100 })} />
          </Field>
        </div>
        <Field
          label="Exchange rates to the main currency"
          hint="One per line: EUR=1.08. Accounts in a currency without a rate stay out of the all-accounts total."
        >
          <textarea
            className={inputCls}
            rows={3}
            value={rates}
            onChange={(e) => setRates(e.target.value)}
            placeholder={'EUR=1.08\nGBP=1.27'}
          />
        </Field>
        <Field label="Sessions">
          <SessionsEditor value={s.sessions} onChange={(sessions) => setS({ ...s, sessions })} />
        </Field>
        <Field label="My trading rules" hint="Claude checks your behaviour against these in every review.">
          <textarea className={inputCls} rows={6} value={s.trading_rules} onChange={(e) => setS({ ...s, trading_rules: e.target.value })} placeholder={'1. Risk max 1% per trade\n2. Always use a stop-loss…'} />
        </Field>
        {save.error && <ErrorBox error={save.error} />}
        {save.isSuccess && <p className="text-xs text-pos">Saved</p>}
      </div>
    </Card>
  )
}

function TagsCard({ tags }: { tags: Tags }) {
  const qc = useQueryClient()
  const save = useMutation({
    mutationFn: ({ category, names }: { category: string; names: string[] }) => api.putTags(category, names),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['tags'] }),
  })
  return (
    <Card title="Tag lists">
      <div className="space-y-4">
        {(['setup', 'emotion', 'mistake'] as const).map((cat) => (
          <TagList key={cat} label={`${cat[0].toUpperCase()}${cat.slice(1)}s`} names={tags[cat]} onSave={(names) => save.mutate({ category: cat, names })} />
        ))}
        <p className="text-xs text-muted">New tags you type on a trade (or Claude adds) are added here automatically. Removing a tag doesn't change past trades.</p>
      </div>
    </Card>
  )
}

function TagList({ label, names, onSave }: { label: string; names: string[]; onSave: (n: string[]) => void }) {
  const [draft, setDraft] = useState('')
  return (
    <Field label={label}>
      <div className="flex flex-wrap gap-1.5">
        {names.map((n) => (
          <span key={n} className="inline-flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs text-ink-2">
            {n}
            <button type="button" aria-label={`Remove ${n}`} onClick={() => onSave(names.filter((x) => x !== n))} className="text-muted hover:text-neg">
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
          placeholder="Add + Enter"
          aria-label={`Add ${label}`}
          className="w-28 rounded-md border border-dashed border-border bg-transparent px-2 py-1 text-xs text-ink placeholder:text-muted focus:outline-none"
        />
      </div>
    </Field>
  )
}

function DataCard() {
  const qc = useQueryClient()
  const backup = useMutation({ mutationFn: api.backup })
  const importCsv = useMutation({
    mutationFn: api.importTrades,
    onSuccess: () => qc.invalidateQueries(),
  })
  return (
    <Card title="Data">
      <div className="space-y-2 text-sm text-ink-2">
        <p>
          A copy of the journal is written to <code>data/backups</code> on every start, one per day, and the last seven are kept.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button onClick={() => backup.mutate()} disabled={backup.isPending}>
            <Save size={14} /> {backup.isPending ? 'Saving…' : 'Back up now'}
          </Button>
          {backup.data && <span className="break-all text-xs text-pos">{backup.data.file}</span>}
        </div>
        {backup.error && <ErrorBox error={backup.error} />}
        <p>Every closed trade, or the per-instrument report, as a CSV file for Excel or another journal.</p>
        <div className="flex flex-wrap items-center gap-2">
          <a
            href="/api/export/trades.csv"
            download
            className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 text-sm font-medium text-ink transition-colors hover:bg-surface-3"
          >
            <Download size={14} /> Trades CSV
          </a>
          <a
            href="/api/export/report.csv"
            download
            className="inline-flex h-9 items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 text-sm font-medium text-ink transition-colors hover:bg-surface-3"
          >
            <Download size={14} /> Report CSV
          </a>
        </div>
        <div className="space-y-2 border-t border-border pt-3">
          <p>
            Import trades from another broker's CSV. They become manual trades, so they can be edited later; rows already in the
            journal are skipped.
          </p>
          <label className="inline-flex cursor-pointer items-center gap-1.5 rounded-xl border border-border bg-surface-2 px-3.5 py-2 text-sm font-medium text-ink transition-colors hover:bg-surface-3">
            <Upload size={14} /> {importCsv.isPending ? 'Importing…' : 'Import CSV'}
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
              Imported {importCsv.data.imported}, skipped {importCsv.data.skipped}.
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

export function SettingsPage() {
  const { data: settings, error } = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const { data: tags } = useQuery({ queryKey: ['tags'], queryFn: api.tags })
  return (
    <>
      <PageHeader title="Settings" />
      {error && <ErrorBox error={error} />}
      <div className="grid gap-4 lg:grid-cols-2">
        <div className="space-y-4">
          <Mt5Card />
          <ClaudeCard />
        </div>
        <div className="space-y-4">
          {settings ? <PreferencesCard settings={settings} /> : <Spinner />}
          {tags && <TagsCard tags={tags} />}
          <DataCard />
        </div>
      </div>
    </>
  )
}
