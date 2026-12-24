import { describe, expect, it } from 'vitest'
import { assetMoves, assetsFor, forecastNote, recentPastIds } from './news'
import type { NewsEvent } from './types'

const event: NewsEvent = {
  id: 1,
  title: 'Core CPI m/m',
  country: 'USD',
  impact: 'High',
  time: '2026-12-01T13:30:00Z',
  forecast: '0.3%',
  previous: '0.2%',
  actual: null,
  details: null,
}

describe('forecastNote', () => {
  it('explains the consensus while the release is ahead', () => {
    const note = forecastNote(event, true)
    expect(note).toContain('Consensus forecast: 0.3%')
    expect(note).toContain('previous: 0.2%')
    expect(note).toContain('gap between the print and the forecast')
  })

  it('says when no consensus has been published yet', () => {
    expect(forecastNote({ ...event, forecast: null }, true)).toContain('No consensus forecast yet')
  })

  it('stops once the event has passed', () => {
    expect(forecastNote(event, false)).toBeNull()
  })
})

describe('assetMoves', () => {
  it('lifts a pair with the event currency in the base and drops it in the quote', () => {
    expect(assetMoves('USD', true).find((m) => m.symbol === 'EURUSD')).toMatchObject({ up: false })
    expect(assetMoves('USD', true).find((m) => m.symbol === 'XAUUSD')).toMatchObject({ up: false })
    expect(assetMoves('GBP', true).find((m) => m.symbol === 'GBPUSD')).toMatchObject({ up: true })
  })

  it('flips every sign when the surprise is weak', () => {
    expect(assetMoves('USD', false).find((m) => m.symbol === 'EURUSD')).toMatchObject({ up: true })
    expect(assetMoves('USD', false).find((m) => m.symbol === 'XAUUSD')).toMatchObject({ up: true })
  })

  it('marks indices as regime-dependent and leaves oil without a sign', () => {
    expect(assetMoves('USD', true).find((m) => m.symbol === 'NDX100')?.hedged).toBe(true)
    expect(assetMoves('CAD', true).find((m) => m.symbol === 'oil')?.up).toBeNull()
  })

  it('returns nothing for a currency without instruments', () => {
    expect(assetMoves('CNY', true)).toEqual([])
    expect(assetMoves('XXX', true)).toEqual([])
  })

  it('names the same symbols the plain asset list prints', () => {
    for (const currency of ['USD', 'EUR', 'GBP', 'JPY', 'AUD', 'CAD', 'CHF', 'NZD']) {
      for (const move of assetMoves(currency, true)) {
        expect(assetsFor(currency)).toContain(move.symbol)
      }
    }
  })
})

describe('recentPastIds', () => {
  const now = Date.parse('2026-12-01T12:00:00Z')
  const at = (id: number, time: string): NewsEvent => ({ ...event, id, time })

  it('keeps the three latest finished events in any input order', () => {
    const events = [
      at(1, '2026-12-01T08:00:00Z'),
      at(2, '2026-12-01T10:00:00Z'),
      at(3, '2026-12-01T11:00:00Z'),
      at(4, '2026-12-01T09:00:00Z'),
      at(5, '2026-12-01T13:00:00Z'),
    ]
    expect([...recentPastIds(events, now)].sort()).toEqual([2, 3, 4])
  })

  it('ignores events that have not started yet', () => {
    expect([...recentPastIds([at(1, '2026-12-01T13:00:00Z')], now)]).toEqual([])
  })
})
