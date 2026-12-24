import { format, formatDistanceToNowStrict, parseISO } from 'date-fns'
import { enUS, ru } from 'date-fns/locale'
import { durationUnits, getLang, localeCode, translate } from './locale'

const MINUS = '−'

const dateLocale = () => (getLang() === 'ru' ? ru : enUS)

export function money(v: number | null | undefined, opts: { sign?: boolean; decimals?: number } = {}): string {
  if (v === null || v === undefined) return '—'
  const { sign = true, decimals = Math.abs(v) >= 1000 ? 0 : 2 } = opts
  const body = Math.abs(v).toLocaleString(localeCode(getLang()), { minimumFractionDigits: decimals, maximumFractionDigits: decimals })
  if (v < 0) return `${MINUS}${body}`
  return sign && v > 0 ? `+${body}` : body
}

export function compactMoney(v: number): string {
  const a = Math.abs(v)
  const body = a >= 1000 ? `${(a / 1000).toFixed(a >= 10000 ? 0 : 1)}k` : a.toFixed(0)
  return v < 0 ? `${MINUS}${body}` : v > 0 ? `+${body}` : body
}

/** Account amounts: currency symbol, always 2 decimals, minus sign only. */
export function currency(v: number | null | undefined, ccy = 'USD'): string {
  if (v === null || v === undefined) return '—'
  try {
    return new Intl.NumberFormat(localeCode(getLang()), { style: 'currency', currency: ccy, currencyDisplay: 'narrowSymbol', minimumFractionDigits: 2 })
      .format(v)
      .replace('-', MINUS)
  } catch {
    return `${money(v, { sign: false, decimals: 2 })} ${ccy}`
  }
}

/** Axis ticks for absolute values (balances): 23.8k. */
export const abbr = (v: number) => (Math.abs(v) >= 1000 ? `${(v / 1000).toFixed(Math.abs(v) >= 100000 ? 0 : 1)}k` : v.toFixed(0))

export const pct = (v: number | null | undefined, decimals = 0) =>
  v === null || v === undefined ? '—' : `${(v * 100).toFixed(decimals)}%`

export const ratio = (v: number | null | undefined, decimals = 2) =>
  v === null || v === undefined ? '—' : v.toFixed(decimals)

export function rMult(v: number | null | undefined): string {
  if (v === null || v === undefined) return '—'
  return `${v < 0 ? MINUS : v > 0 ? '+' : ''}${Math.abs(v).toFixed(2)}R`
}

export function price(v: number | null | undefined): string {
  if (v === null || v === undefined) return '—'
  const abs = Math.abs(v)
  const decimals = abs >= 1000 ? 2 : abs >= 10 ? 3 : 5
  return v.toFixed(decimals).replace(/0+$/, '').replace(/\.$/, '')
}

export function duration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return '—'
  const u = durationUnits(getLang())
  const m = Math.round(seconds / 60)
  if (m < 60) return `${m}${u.m}`
  const h = Math.floor(m / 60)
  if (h < 24) return `${h}${u.h} ${m % 60}${u.m}`
  return `${Math.floor(h / 24)}${u.d} ${h % 24}${u.h}`
}

export const minutes = (v: number | null | undefined) => (v === null || v === undefined ? '—' : duration(v * 60))

export const dt = (iso: string | null | undefined, f = 'd MMM yyyy HH:mm') => (iso ? format(parseISO(iso), f, { locale: dateLocale() }) : '—')

export const ago = (iso: string | null | undefined) =>
  iso ? formatDistanceToNowStrict(parseISO(iso), { locale: dateLocale(), addSuffix: true }) : translate(getLang(), 'never')

/** `in 12 min`, `in 3h 05m`, `in 2d 4h` — rounded up so a release never reads `in 0 min`. */
export function until(ms: number, tr: (key: string, vars?: Record<string, string | number>) => string): string {
  const mins = Math.ceil(ms / 60_000)
  if (mins <= 0) return tr('now')
  if (mins < 60) return tr('in {n} min', { n: mins })
  const hours = Math.floor(mins / 60)
  if (hours < 24)
    return mins % 60
      ? tr('in {h}h {m}m', { h: hours, m: String(mins % 60).padStart(2, '0') })
      : tr('in {h}h', { h: hours })
  return tr('in {d}d {h}h', { d: Math.floor(hours / 24), h: hours % 24 })
}

export const pnlClass = (v: number | null | undefined) =>
  v === null || v === undefined || v === 0 ? 'text-ink-2' : v > 0 ? 'text-pos' : 'text-neg'

export const titleCase = (s: string) => s.replace(/_/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase())

const CLOSE_REASONS: Record<string, string> = {
  sl: 'Stop-loss',
  tp: 'Take-profit',
  manual: 'Manual',
  expert: 'EA',
  stop_out: 'Stop-out',
  reversal: 'Reversal',
}

export const closeReason = (r: string | null | undefined) =>
  r ? translate(getLang(), CLOSE_REASONS[r] ?? titleCase(r)) : '—'
