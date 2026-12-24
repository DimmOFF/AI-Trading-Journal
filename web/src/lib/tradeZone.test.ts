import { describe, expect, it } from 'vitest'
import { tradeZone } from './tradeZone'

describe('tradeZone', () => {
  it('ends a short profit zone at the actual close, not the planned target', () => {
    expect(tradeZone('short', 100, 110, 80, 90)).toEqual({ gain: 90, stop: 110 })
  })

  it('leaves no profit zone when a short closes against the entry', () => {
    expect(tradeZone('short', 100, 110, 80, 105).gain).toBeNull()
  })

  it('widens the risk zone when the close is past the stop', () => {
    expect(tradeZone('short', 100, 110, 80, 115).stop).toBe(115)
  })

  it('keeps the planned target while a long is open', () => {
    expect(tradeZone('long', 100, 90, 120, null)).toEqual({ gain: 120, stop: 90 })
  })
})
