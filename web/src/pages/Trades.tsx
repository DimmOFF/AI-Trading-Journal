import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Plus, Search, X } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { TagPicker } from '../components/TagPicker'
import { TradeTable } from '../components/TradeTable'
import { Button, compactInputCls, Empty, ErrorBox, Field, inputCls, Modal, PageHeader, PeriodPicker, Pnl, Spinner } from '../components/ui'
import { api } from '../lib/api'
import { useAccount } from '../lib/account'
import { useT } from '../lib/i18n'
import { PERIODS, rangeLabel, rangeParams, usePeriod, type Preset, type Range } from '../lib/period'

const PAGE = 50

const FILTERS = ['instrument', 'direction', 'outcome', 'status', 'setup', 'emotion', 'mistake', 'source', 'session', 'weekday', 'hour', 'q'] as const

const WEEKDAY_LABELS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']

export function TradesPage() {
  const { t } = useT()
  const { range: globalRange } = usePeriod()
  const { params: accountParams } = useAccount()
  const [params, setParams] = useSearchParams()
  const [logOpen, setLogOpen] = useState(false)
  useEffect(() => {
    if (params.get('log') !== '1') return
    setLogOpen(true)
    const next = new URLSearchParams(params)
    next.delete('log')
    setParams(next, { replace: true })
  }, [params, setParams])
  const sort = params.get('sort') ?? '-time'
  const page = Number(params.get('page') ?? 0)
  const filters = Object.fromEntries(FILTERS.map((k) => [k, params.get(k) ?? (k === 'status' ? 'all' : '')]))
  const weekday = params.get('weekday')
  const hour = params.get('hour')

  // The trades period is local: a `from`/`to` or `period` in the URL wins,
  // otherwise it copies the global period. Picking one here never touches it.
  const fromParam = params.get('from')
  const toParam = params.get('to')
  const presetParam = params.get('period')
  const range: Range =
    fromParam && toParam
      ? { kind: 'custom', from: fromParam, to: toParam }
      : PERIODS.some((p) => p.value === presetParam)
        ? { kind: 'preset', value: presetParam as Preset }
        : globalRange

  const setLocalRange = (r: Range) => {
    const next = new URLSearchParams(params)
    for (const k of ['period', 'from', 'to', 'page']) next.delete(k)
    for (const [k, v] of Object.entries(rangeParams(r))) next.set(k, v)
    setParams(next, { replace: true })
  }

  const set = (k: string, v: string) => {
    const next = new URLSearchParams(params)
    if (v) next.set(k, v)
    else next.delete(k)
    if (k !== 'page') next.delete('page')
    setParams(next, { replace: true })
  }

  const query = { ...rangeParams(range), ...accountParams, sort, limit: PAGE, offset: page * PAGE, ...filters }
  const { data, isLoading, error, isFetching } = useQuery({
    queryKey: ['trades', query],
    queryFn: () => api.trades(query),
    placeholderData: keepPreviousData,
  })
  const { data: tags } = useQuery({ queryKey: ['tags'], queryFn: api.tags })
  const { data: settings } = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const { data: instruments } = useQuery({ queryKey: ['instruments', 'all', accountParams], queryFn: () => api.instruments({ period: 'all', ...accountParams }) })
  const pageNet = data?.items.reduce((s, t) => s + (t.status === 'closed' ? t.net_pnl : 0), 0) ?? 0

  const select = (k: string, label: string, options: (string | [string, string])[]) => (
    <select aria-label={label} className={`${compactInputCls} py-1.5`} value={filters[k]} onChange={(e) => set(k, e.target.value)}>
      <option value={k === 'status' ? 'all' : ''}>{t(label)}</option>
      {options.map((o) => {
        const [value, text] = Array.isArray(o) ? o : [o, o]
        return (
          <option key={value} value={value}>
            {t(text)}
          </option>
        )
      })}
    </select>
  )

  return (
    <>
      <PageHeader title={t('Trades')} sub={data ? `${t('{n} trades', { n: data.total })} · ${rangeLabel(range)}${isFetching ? ` · ${t('updating…')}` : ''}` : rangeLabel(range)}>
        <PeriodPicker range={range} onChange={setLocalRange} />
        <Button variant="primary" onClick={() => setLogOpen(true)}>
          <Plus size={15} /> {t('Log trade')}
        </Button>
      </PageHeader>

      <div className="mb-3 flex flex-wrap items-center gap-2">
        <div className="relative">
          <Search size={14} className="absolute top-1/2 left-2.5 -translate-y-1/2 text-muted" />
          <input
            aria-label={t('Search notes')}
            className={`${compactInputCls} w-52 py-1.5 pl-8`}
            placeholder={t('Search notes, setup…')}
            defaultValue={filters.q}
            onKeyDown={(e) => e.key === 'Enter' && set('q', (e.target as HTMLInputElement).value)}
          />
        </div>
        {select('instrument', 'All instruments', instruments?.map((i) => i.instrument) ?? [])}
        {select('direction', 'Both sides', [['long', 'Long'], ['short', 'Short']])}
        {select('outcome', 'Wins & losses', [['win', 'Winners'], ['loss', 'Losers'], ['breakeven', 'Breakeven']])}
        {select('status', 'Open & closed', [['closed', 'Closed'], ['open', 'Open']])}
        {select('session', 'All sessions', settings?.sessions.map((s) => s.name) ?? [])}
        {select('setup', 'All setups', tags?.setup ?? [])}
        {select('emotion', 'Any emotion', tags?.emotion ?? [])}
        {select('mistake', 'Any mistake', tags?.mistake ?? [])}
        {select('source', 'MT5 & manual', [['mt5', 'MT5'], ['manual', 'Manual']])}
        {(weekday !== null || hour !== null) && (
          <span className="inline-flex items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1 text-xs text-ink-2">
            {t('Opened')}
            {weekday !== null && ` ${t(WEEKDAY_LABELS[Number(weekday)] ?? '')}`}
            {hour !== null && ` ${hour.padStart(2, '0')}:00`}
            <button
              aria-label={t('Remove day and hour filter')}
              className="cursor-pointer text-muted hover:text-ink"
              onClick={() => {
                const next = new URLSearchParams(params)
                next.delete('weekday')
                next.delete('hour')
                setParams(next, { replace: true })
              }}
            >
              <X size={12} />
            </button>
          </span>
        )}
        {FILTERS.some((k) => params.get(k)) && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              const next = new URLSearchParams(params)
              for (const k of FILTERS) next.delete(k)
              next.delete('page')
              setParams(next, { replace: true })
            }}
          >
            {t('Clear filters')}
          </Button>
        )}
      </div>

      {isLoading && <Spinner />}
      {error && <ErrorBox error={error} />}
      {data && data.items.length === 0 && <Empty title={t('No trades match these filters')} />}
      {data && data.items.length > 0 && (
        <>
          <TradeTable trades={data.items} sort={sort} onSort={(s) => set('sort', s)} />
          <div className="mt-3 flex items-center justify-between text-sm text-muted">
            <span>
              {t('Showing {from}–{to} of {total} · closed P&L on this page', { from: page * PAGE + 1, to: page * PAGE + data.items.length, total: data.total })}{' '}
              <Pnl value={pageNet} />
            </span>
            <div className="flex gap-2">
              <Button size="sm" disabled={page === 0} onClick={() => set('page', String(page - 1))}>
                {t('Previous')}
              </Button>
              <Button size="sm" disabled={(page + 1) * PAGE >= data.total} onClick={() => set('page', String(page + 1))}>
                {t('Next')}
              </Button>
            </div>
          </div>
        </>
      )}
      {logOpen && <LogTradeModal open onClose={() => setLogOpen(false)} />}
    </>
  )
}

function LogTradeModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useT()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { data: tags } = useQuery({ queryKey: ['tags'], queryFn: api.tags })
  const [form, setForm] = useState<Record<string, string>>({ direction: 'long' })
  const [emotions, setEmotions] = useState<string[]>([])
  const [mistakes, setMistakes] = useState<string[]>([])
  const [warnings, setWarnings] = useState<string[]>([])
  const num = (k: string) => (form[k] ? Number(form[k]) : null)
  const create = useMutation({
    mutationFn: () =>
      api.createTrade({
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
        setup: form.setup || null,
        notes: form.notes || null,
        emotions,
        mistakes,
      }),
    onSuccess: (res) => {
      qc.invalidateQueries()
      if (res.warnings.length) setWarnings(res.warnings)
      else {
        onClose()
        navigate(`/trades/${res.trade.id}`)
      }
    },
  })
  const input = (k: string, label: string, type = 'number', extra: Record<string, string> = {}) => (
    <Field label={label}>
      <input className={inputCls} type={type} step="any" value={form[k] ?? ''} onChange={(e) => setForm({ ...form, [k]: e.target.value })} {...extra} />
    </Field>
  )
  const submit = (e: FormEvent) => {
    e.preventDefault()
    create.mutate()
  }
  return (
    <Modal open={open} onClose={onClose} title={t('Log a trade manually')}>
      <p className="mb-4 text-sm text-muted">
        {t("For trades MT5 doesn't know about. MT5 trades sync automatically — add notes to them from the trade page instead.")}
      </p>
      <form onSubmit={submit} className="space-y-3">
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          {input('symbol', t('Instrument'), 'text', { required: 'true', placeholder: 'EURUSD' })}
          <Field label={t('Side')}>
            <select className={inputCls} value={form.direction} onChange={(e) => setForm({ ...form, direction: e.target.value })}>
              <option value="long">{t('Long')}</option>
              <option value="short">{t('Short')}</option>
            </select>
          </Field>
          {input('volume', t('Lots'))}
          {input('pnl', t('P&L (money)'))}
          {input('entry_price', t('Entry'), 'number', { required: 'true' })}
          {input('exit_price', t('Exit'))}
          {input('stop_loss', t('Stop-loss'))}
          {input('take_profit', t('Take-profit'))}
          <div className="col-span-2">{input('open_time', t('Opened'), 'datetime-local')}</div>
          <div className="col-span-2">{input('close_time', t('Closed'), 'datetime-local')}</div>
        </div>
        <Field label={t('Setup')}>
          <input className={inputCls} list="setups" value={form.setup ?? ''} onChange={(e) => setForm({ ...form, setup: e.target.value })} />
          <datalist id="setups">
            {tags?.setup.map((s) => (
              <option key={s} value={s} />
            ))}
          </datalist>
        </Field>
        <Field label={t('Emotions')}>
          <TagPicker options={tags?.emotion ?? []} value={emotions} onChange={setEmotions} />
        </Field>
        <Field label={t('Mistakes')}>
          <TagPicker options={tags?.mistake ?? []} value={mistakes} onChange={setMistakes} tone="neg" />
        </Field>
        <Field label={t('Notes')}>
          <textarea className={inputCls} rows={3} value={form.notes ?? ''} onChange={(e) => setForm({ ...form, notes: e.target.value })} />
        </Field>
        {create.error && <ErrorBox error={create.error} />}
        {warnings.length > 0 && (
          <div className="rounded-lg border border-warn/40 bg-warn/10 p-3 text-sm text-warn">
            {t('Saved, with notes:')}
            <ul className="mt-1 list-disc pl-5">
              {warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          </div>
        )}
        <div className="flex justify-end gap-2">
          <Button type="button" onClick={onClose}>
            {t(warnings.length ? 'Close' : 'Cancel')}
          </Button>
          {!warnings.length && (
            <Button variant="primary" type="submit" disabled={create.isPending}>
              {t('Save trade')}
            </Button>
          )}
        </div>
      </form>
    </Modal>
  )
}
