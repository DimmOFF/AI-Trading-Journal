import { useQuery, useQueryClient } from '@tanstack/react-query'
import { format, parseISO } from 'date-fns'
import { enUS, ru } from 'date-fns/locale'
import { createContext, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { api } from './api'
import { getLang, translate } from './locale'
import type { PeriodRange } from './types'

export const PERIODS = [
  { value: 'week', label: '7D', long: 'Last 7 days' },
  { value: 'month', label: '30D', long: 'Last 30 days' },
  { value: 'quarter', label: '90D', long: 'Last 90 days' },
  { value: 'year', label: '1Y', long: 'Last 12 months' },
  { value: 'all', label: 'All', long: 'All time' },
] as const

export type Preset = (typeof PERIODS)[number]['value']

/** A rolling preset, or a custom inclusive date range (YYYY-MM-DD). */
export type Range = PeriodRange

const KEY = 'tj.range'
const DEFAULT: Range = { kind: 'preset', value: 'month' }

function parseRange(value: unknown): Range | null {
  if (!value || typeof value !== 'object') return null
  const r = value as Range
  if (r.kind === 'preset' && PERIODS.some((p) => p.value === r.value)) return r
  if (r.kind === 'custom' && /^\d{4}-\d{2}-\d{2}$/.test(r.from) && /^\d{4}-\d{2}-\d{2}$/.test(r.to)) return r
  return null
}

function load(): Range {
  try {
    const raw = localStorage.getItem(KEY)
    return raw ? (parseRange(JSON.parse(raw)) ?? DEFAULT) : DEFAULT
  } catch {
    return DEFAULT
  }
}

export function rangeLabel(r: Range): string {
  const locale = getLang() === 'ru' ? ru : enUS
  if (r.kind === 'preset') return translate(getLang(), PERIODS.find((p) => p.value === r.value)!.long)
  const from = parseISO(r.from)
  const to = parseISO(r.to)
  if (r.from === r.to) return format(from, 'd MMM yyyy', { locale })
  const sameYear = from.getFullYear() === to.getFullYear()
  return `${format(from, sameYear ? 'd MMM' : 'd MMM yyyy', { locale })} – ${format(to, 'd MMM yyyy', { locale })}`
}

/** API query parameters for a range: `{period}` or `{from, to}`. */
export function rangeParams(r: Range): Record<string, string> {
  return r.kind === 'preset' ? { period: r.value } : { from: r.from, to: r.to }
}

interface PeriodCtx {
  range: Range
  setRange: (r: Range) => void
  /** Query parameters for the API: `{period}` or `{from, to}`. */
  params: Record<string, string>
  label: string
}

const Ctx = createContext<PeriodCtx | null>(null)

export function PeriodProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient()
  const prefs = useQuery({ queryKey: ['prefs'], queryFn: api.prefs })
  const [range, setState] = useState<Range>(load)
  const touched = useRef(false)

  useEffect(() => {
    if (touched.current || !prefs.data) return
    touched.current = true
    const stored = parseRange(prefs.data.period)
    if (stored) {
      setState(stored)
      return
    }
    // First run after the config file appeared: keep the old localStorage
    // choice and write it to config.json from now on.
    const current = load()
    setState(current)
    api
      .patchPrefs({ period: current })
      .then((next) => qc.setQueryData(['prefs'], next))
      .catch(() => {})
  }, [prefs.data, qc])

  const value = useMemo<PeriodCtx>(() => {
    const params = rangeParams(range)
    return {
      range,
      params,
      label: rangeLabel(range),
      setRange: (r) => {
        touched.current = true
        setState(r)
        try {
          localStorage.setItem(KEY, JSON.stringify(r))
        } catch {
          /* storage unavailable */
        }
        api
          .patchPrefs({ period: r })
          .then((next) => qc.setQueryData(['prefs'], next))
          .catch(() => {})
      },
    }
  }, [range, qc])
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>
}

export function usePeriod(): PeriodCtx {
  const ctx = useContext(Ctx)
  if (!ctx) throw new Error('usePeriod must be used inside PeriodProvider')
  return ctx
}
