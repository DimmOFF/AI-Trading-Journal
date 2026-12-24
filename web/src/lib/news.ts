import { format } from 'date-fns'
import { dt } from './format'
import { getLang, translate } from './locale'
import type { NewsEvent } from './types'

const t = (key: string, vars?: Record<string, string | number>) => translate(getLang(), key, vars)

/** Plain-English reading of a release: what it is and what each surprise does. */
export interface EventBrief {
  what: string
  up: string
  down: string
}

const GENERIC: EventBrief = {
  what: "A scheduled economic release. The forecast is the market's consensus for the print; the actual is compared with it, and the gap — the surprise — is what moves the currency.",
  up: 'Above forecast: the currency usually strengthens.',
  down: 'Below forecast: the currency usually weakens.',
}

// Order matters: the first match wins, so put the specific names first.
const BRIEFS: { test: RegExp; brief: EventBrief }[] = [
  {
    test: /core pce|pce price/,
    brief: {
      what: "The Fed's preferred inflation gauge. It moves rate expectations more than almost anything else.",
      up: 'Hotter inflation: USD up, gold and stocks under pressure as rate cuts move further away.',
      down: 'Cooler inflation: USD down, gold and stocks supported as rate cuts come closer.',
    },
  },
  {
    test: /cpi|consumer price/,
    brief: {
      what: 'Consumer inflation. It sets the tone for interest rates and is the most watched monthly number.',
      up: 'Hotter inflation: the currency usually strengthens; stocks and gold often fall.',
      down: 'Cooler inflation: the currency usually weakens; stocks and gold often rise.',
    },
  },
  {
    test: /ppi|producer price/,
    brief: {
      what: 'Prices paid by producers. An early signal of consumer inflation further down the line.',
      up: 'Hotter producer prices: the currency firms up; risk assets may slip.',
      down: 'Cooler producer prices: the currency softens; risk assets may get a lift.',
    },
  },
  {
    test: /non-?farm|payrolls|employment change/,
    brief: {
      what: 'Jobs added outside farming. The headline labour report and a big driver of rate expectations.',
      up: 'Strong jobs: the currency strengthens; bonds fall. A very hot print can also hurt stocks through rate fears.',
      down: 'Weak jobs: the currency weakens; stocks often rise on hopes of rate cuts.',
    },
  },
  {
    test: /unemployment/,
    brief: {
      what: 'The share of the workforce without a job.',
      up: 'Higher unemployment: the currency usually weakens and rate-cut odds rise.',
      down: 'Lower unemployment: the currency usually strengthens.',
    },
  },
  {
    test: /average earnings|wage/,
    brief: {
      what: 'Wage growth, a sticky part of inflation that central banks watch closely.',
      up: 'Hot wages: the currency up, stocks under pressure.',
      down: 'Cool wages: the currency down, stocks supported.',
    },
  },
  {
    test: /interest rate|rate decision|fomc|federal funds|bank rate|ecb|boe|boj/,
    brief: {
      what: "The central bank's policy rate and the statement around it. The wording often matters more than the number.",
      up: 'A hike or hawkish tone: the currency up, risk assets down.',
      down: 'A cut or dovish tone: the currency down, risk assets up.',
    },
  },
  {
    test: /gdp/,
    brief: {
      what: 'Total output growth. It shows whether the economy is speeding up or slowing down.',
      up: 'Strong growth: the currency and stocks usually rise.',
      down: 'Weak growth: the currency and stocks usually fall, unless it invites rate cuts.',
    },
  },
  {
    test: /pmi|purchasing managers/,
    brief: {
      what: 'A survey of purchasing managers. Above 50 means expansion, below 50 contraction.',
      up: 'Above forecast: the currency and cyclical stocks firm up.',
      down: 'Below forecast: the currency and cyclical stocks soften.',
    },
  },
  {
    test: /retail sales/,
    brief: {
      what: 'Consumer spending, the biggest part of most developed economies.',
      up: 'Strong spending: the currency strengthens.',
      down: 'Weak spending: the currency weakens.',
    },
  },
  {
    test: /consumer confidence|sentiment/,
    brief: {
      what: 'A survey of how optimistic households feel about the economy.',
      up: 'Better mood: the currency and stocks firm up modestly.',
      down: 'Worse mood: a risk-off tone, the currency and stocks soften.',
    },
  },
  {
    test: /jobless claims|claims/,
    brief: {
      what: 'New claims for unemployment benefits, a weekly read on the labour market.',
      up: 'More claims: the currency weakens.',
      down: 'Fewer claims: the currency strengthens.',
    },
  },
  {
    test: /crude oil inventories|oil inventories/,
    brief: {
      what: 'US crude stockpiles. It moves oil first and the Canadian dollar with it.',
      up: 'A build: oil and CAD under pressure.',
      down: 'A draw: oil and CAD supported.',
    },
  },
  {
    test: /trade balance/,
    brief: {
      what: 'Exports minus imports. It reflects demand for a country’s goods and its currency.',
      up: 'A smaller deficit or a surplus: the currency firms up.',
      down: 'A wider deficit: the currency softens.',
    },
  },
  {
    test: /housing|building permits|home sales/,
    brief: {
      what: 'Housing activity, one of the most rate-sensitive parts of the economy.',
      up: 'Strong housing: the currency firms up.',
      down: 'Weak housing: the currency softens.',
    },
  },
  {
    test: /adp/,
    brief: {
      what: 'A private payrolls preview ahead of the official jobs report.',
      up: 'Strong ADP: the currency firms up into the jobs report.',
      down: 'Weak ADP: the currency softens into the jobs report.',
    },
  },
]

export function briefFor(event: NewsEvent): EventBrief {
  const title = event.title.toLowerCase()
  const brief = BRIEFS.find((entry) => entry.test.test(title))?.brief ?? GENERIC
  return { what: t(brief.what), up: t(brief.up), down: t(brief.down) }
}

/**
 * What the consensus forecast means while a release is still ahead. Null once
 * the event has passed, when the actual print is the story.
 */
export function forecastNote(event: NewsEvent, upcoming: boolean): string | null {
  if (!upcoming) return null
  const previous = event.previous ? t(' · previous: {value}', { value: event.previous }) : ''
  if (!event.forecast) {
    return t('No consensus forecast yet{previous}. The first print sets the surprise.', { previous })
  }
  return t(
    'Consensus forecast: {forecast}{previous}. The consensus is usually already in the price; the move comes from the gap between the print and the forecast.',
    { forecast: event.forecast, previous },
  )
}

interface AssetRef {
  symbol: string
  /** Indices can flip with the rates regime, so the UI marks them. */
  hedged?: boolean
  /** A reference with no tradeable direction, such as oil for CAD. */
  flat?: boolean
}

// The assets the app already names for a currency; `refs` is the same list as symbols.
const ASSETS: Record<string, { text: string; refs: AssetRef[] }> = {
  USD: {
    text: 'EURUSD, GBPUSD, XAUUSD, US indices (NDX100, DJI30)',
    refs: [
      { symbol: 'EURUSD' },
      { symbol: 'GBPUSD' },
      { symbol: 'XAUUSD' },
      { symbol: 'NDX100', hedged: true },
      { symbol: 'DJI30', hedged: true },
    ],
  },
  EUR: {
    text: 'EURUSD, EURJPY, GER40',
    refs: [{ symbol: 'EURUSD' }, { symbol: 'EURJPY' }, { symbol: 'GER40', hedged: true }],
  },
  GBP: { text: 'GBPUSD', refs: [{ symbol: 'GBPUSD' }] },
  JPY: {
    text: 'USDJPY, EURJPY, JP225',
    refs: [{ symbol: 'USDJPY' }, { symbol: 'EURJPY' }, { symbol: 'JP225', hedged: true }],
  },
  AUD: { text: 'AUDUSD', refs: [{ symbol: 'AUDUSD' }] },
  CAD: { text: 'USDCAD, oil', refs: [{ symbol: 'USDCAD' }, { symbol: 'oil', flat: true }] },
  CHF: { text: 'USDCHF', refs: [{ symbol: 'USDCHF' }] },
  NZD: { text: 'NZDUSD', refs: [{ symbol: 'NZDUSD' }] },
  CNY: { text: 'AUD, Asian indices', refs: [] },
}

export const assetsFor = (currency: string) => ASSETS[currency]?.text ?? t('the currency and its pairs')

export interface AssetMove {
  symbol: string
  /** True when the asset is expected to rise on this surprise; null when it has no sign. */
  up: boolean | null
  hedged: boolean
}

/**
 * The typical first reaction of each asset when the event currency surprises
 * above (strong) or below (weak) the consensus. A currency in the base of a
 * pair lifts it; in the quote, it lowers it. Gold and indices move against the
 * currency. Deterministic on purpose: this is a heuristic, not a forecast.
 */
export function assetMoves(currency: string, strong: boolean): AssetMove[] {
  const refs = ASSETS[currency]?.refs ?? []
  return refs.map((ref) => ({
    symbol: ref.symbol,
    up: ref.flat ? null : ref.symbol.slice(0, 3) === currency ? strong : !strong,
    hedged: Boolean(ref.hedged),
  }))
}

/** The window where a new trade would run into the event, when the account has a news rule. */
export function riskWindow(event: NewsEvent, minutes: number): [Date, Date] | null {
  if (minutes <= 0 || event.impact !== 'High') return null
  const at = new Date(event.time).getTime()
  return [new Date(at - minutes * 60_000), new Date(at + minutes * 60_000)]
}

export function dayPlan(events: NewsEvent[], minutes: number): string[] {
  const high = events.filter((event) => event.impact === 'High')
  if (high.length === 0) return [t('No high-impact news left today.')]
  return high.map((event) => {
    const window = riskWindow(event, minutes)
    const head = `${dt(event.time, 'HH:mm')} ${event.country} ${event.title}`
    return window
      ? t('{head} — avoid new {currency} trades {from}–{to}', {
          head,
          currency: event.country,
          from: format(window[0], 'HH:mm'),
          to: format(window[1], 'HH:mm'),
        })
      : head
  })
}

export function weekPlan(events: NewsEvent[]): string[] {
  const high = events.filter((event) => event.impact === 'High')
  if (high.length === 0) return [t('No high-impact news left this week.')]
  const byDay = new Map<string, number>()
  for (const event of high) {
    const day = dt(event.time, 'EEE d MMM')
    byDay.set(day, (byDay.get(day) ?? 0) + 1)
  }
  const busiest = [...byDay.entries()].sort((a, b) => b[1] - a[1])[0]
  const eventsText = high.length === 1 ? t('1 high-impact event') : t('{count} high-impact events', { count: high.length })
  const daysText = byDay.size === 1 ? t('1 day') : t('{count} days', { count: byDay.size })
  return [
    t('{events} across {days}.', { events: eventsText, days: daysText }),
    t('Busiest: {day} ({count}).', { day: busiest[0], count: busiest[1] }),
  ]
}

export function claudePrompt(events: NewsEvent[], accountName: string | null, minutes: number): string {
  const high = events
    .filter((event) => event.impact === 'High')
    .sort((a, b) => a.time.localeCompare(b.time))
    .map((event) => {
      const numbers = event.forecast ? ` (forecast ${event.forecast}, previous ${event.previous ?? '—'})` : ''
      return `- ${dt(event.time, 'EEE d MMM HH:mm')} ${event.country} ${event.title}${numbers}`
    })
  return [
    `I trade ${accountName ?? 'a prop account'} and I want a news-aware plan for this week.`,
    '',
    'High-impact events:',
    ...(high.length ? high : ['- none in the calendar yet']),
    '',
    minutes > 0
      ? `My rule: no new trades within ${minutes} minutes of a high-impact event in one of the instrument's currencies.`
      : 'I have no fixed news pause yet.',
    '',
    'Please: 1) rank the events by how much they matter for FX, gold and indices; 2) list the avoid-windows for entries; 3) give a day-by-day plan with risk notes. No price predictions.',
  ].join('\n')
}

/** Ids of the latest finished events; the list folds every older one away. */
export function recentPastIds(events: NewsEvent[], nowMs: number, keep = 3): Set<number> {
  const past = events.filter((event) => Date.parse(event.time) < nowMs).sort((a, b) => Date.parse(b.time) - Date.parse(a.time))
  return new Set(past.slice(0, keep).map((event) => event.id))
}