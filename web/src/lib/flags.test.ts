import { afterEach, describe, expect, it } from 'vitest'
import { flagDescription, flagTitle } from './flags'
import { setLang } from './locale'
import type { Flag } from './types'

const flag = (patch: Partial<Flag>): Flag => ({
  code: 'size_up_after_loss',
  title: 'Sizing up after a loss',
  severity: 'high',
  description: '1 time the trade right after a loss on the same day was over 1.5x your usual size, net -2.58.',
  trade_ids: [1],
  cost: -2.58,
  count: 1,
  extra: {},
  ...patch,
})

afterEach(() => setLang('en'))

describe('flag text', () => {
  it('keeps the backend text in English', () => {
    const f = flag({})
    expect(flagTitle(f)).toBe('Sizing up after a loss')
    expect(flagDescription(f)).toBe(f.description)
  })

  it('translates the title and rebuilds the description with locale numbers', () => {
    setLang('ru')
    const f = flag({})
    expect(flagTitle(f)).toBe('Увеличение объёма после убытка')
    expect(flagDescription(f)).toBe(
      'Сделок сразу после убытка в тот же день с объёмом больше 1,5× обычного: 1. Результат −2,58.',
    )
  })

  it('fills the dynamic title and description from extra', () => {
    setLang('ru')
    const f = flag({
      code: 'overtrading',
      title: 'More than 3 trades a day',
      count: 2,
      cost: -10,
      extra: { days: ['2026-01-05', '2026-01-06'], limit: 3 },
    })
    expect(flagTitle(f)).toBe('Лимит сделок в день превышен: 3')
    expect(flagDescription(f)).toBe(
      'Дней выше лимита в 3 сделок: 2. Сделок сверх лимита: 2, результат −10,00.',
    )
  })
})
