import { describe, expect, it } from 'vitest'
import { minuteOfDay, sessionClock, sessionStart } from './sessionTime'

const winter = new Date('2026-01-15T12:00:00Z')
const summer = new Date('2026-07-15T12:00:00Z')

describe('sessionClock', () => {
  it('keeps London opening at 08:00 local through its own DST', () => {
    expect(sessionClock('Europe/London', 8, 'Europe/Berlin', winter)).toBe('09:00')
    expect(sessionClock('Europe/London', 8, 'Europe/Berlin', summer)).toBe('09:00')
  })

  it('lets Tokyo stay put while the display zone shifts', () => {
    expect(sessionClock('Asia/Tokyo', 6, 'Europe/Berlin', winter)).toBe('22:00')
    expect(sessionClock('Asia/Tokyo', 6, 'Europe/Berlin', summer)).toBe('23:00')
  })

  it('reads 24 as midnight', () => {
    expect(sessionClock('Europe/London', 24, 'Europe/London', winter)).toBe('00:00')
  })
})

describe('session track', () => {
  it('places an opening hour on the display day', () => {
    expect(minuteOfDay(sessionStart('Asia/Tokyo', 8, winter), 'Europe/Berlin')).toBe(0)
    expect(minuteOfDay(sessionStart('Asia/Tokyo', 8, winter), 'Europe/Kyiv')).toBe(60)
    expect(minuteOfDay(sessionStart('America/New_York', 8, winter), 'Europe/Berlin')).toBe(14 * 60)
  })
})
