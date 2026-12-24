import { describe, expect, it } from 'vitest'
import { closeReason, compactMoney, duration, money, pct, pnlClass, price, rMult, ratio, titleCase } from './format'

// Locale-independent checks: money()/currency() follow the OS locale, so they
// are only checked for sign and missing-value behaviour.
describe('money', () => {
  it('shows a dash for missing values', () => {
    expect(money(null)).toBe('—')
    expect(money(undefined)).toBe('—')
  })

  it('keeps the sign and never prints a hyphen', () => {
    expect(money(12.5)).toMatch(/^\+12[.,]50$/)
    expect(money(-12.5)).toMatch(/^−12[.,]50$/)
    expect(money(0)).not.toMatch(/^[+−]/)
  })
})

describe('compactMoney', () => {
  it('shortens thousands and keeps the sign', () => {
    expect(compactMoney(1500)).toBe('+1.5k')
    expect(compactMoney(-12345)).toBe('−12k')
    expect(compactMoney(0)).toBe('0')
  })
})

describe('rMult', () => {
  it('adds R and the sign', () => {
    expect(rMult(1.5)).toBe('+1.50R')
    expect(rMult(-0.25)).toBe('−0.25R')
    expect(rMult(0)).toBe('0.00R')
    expect(rMult(null)).toBe('—')
  })
})

describe('price', () => {
  it('picks the decimals and trims the zeros', () => {
    expect(price(1.1)).toBe('1.1')
    expect(price(1.123456)).toBe('1.12346')
    expect(price(1234.567)).toBe('1234.57')
    expect(price(null)).toBe('—')
  })
})

describe('duration', () => {
  it('switches from minutes to hours to days', () => {
    expect(duration(45 * 60)).toBe('45m')
    expect(duration((2 * 60 + 5) * 60)).toBe('2h 5m')
    expect(duration(26 * 3600)).toBe('1d 2h')
    expect(duration(null)).toBe('—')
  })
})

describe('pct and ratio', () => {
  it('handles missing values and decimals', () => {
    expect(pct(0.126)).toBe('13%')
    expect(pct(0.126, 1)).toBe('12.6%')
    expect(pct(null)).toBe('—')
    expect(ratio(1.234)).toBe('1.23')
    expect(ratio(undefined)).toBe('—')
  })
})

describe('pnlClass', () => {
  it('maps profit, loss, flat and missing values', () => {
    expect(pnlClass(10)).toBe('text-pos')
    expect(pnlClass(-10)).toBe('text-neg')
    expect(pnlClass(0)).toBe('text-ink-2')
    expect(pnlClass(null)).toBe('text-ink-2')
  })
})

describe('closeReason and titleCase', () => {
  it('translates known reasons and humanizes the rest', () => {
    expect(closeReason('sl')).toBe('Stop-loss')
    expect(closeReason('client_deal')).toBe('Client Deal')
    expect(closeReason(null)).toBe('—')
    expect(titleCase('held_loser_too_long')).toBe('Held Loser Too Long')
  })
})
