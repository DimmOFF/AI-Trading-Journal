import { afterEach, describe, expect, it } from 'vitest'
import { insightText } from './insights'
import { setLang } from './locale'
import type { Insight } from './types'

const insight = (patch: Partial<Insight>): Insight => ({
  scope: 'overall',
  kind: 'neutral',
  code: 'summary',
  text: '240 trades, 43% win rate, net +116, profit factor 1.06, expectancy +0/trade.',
  vars: { trades: 240, wr: 0.43, net: 116, pf: 1.06, exp: 0 },
  impact: 116,
  ...patch,
})

afterEach(() => setLang('en'))

describe('insight text', () => {
  it('keeps the backend sentence in English', () => {
    expect(insightText(insight({}))).toBe(insight({}).text)
  })

  it('rebuilds the summary with Russian numbers', () => {
    setLang('ru')
    expect(insightText(insight({}))).toBe(
      'Сделок: 240, винрейт 43%, результат +116, профит-фактор 1,06, ожидание +0/сделку.',
    )
  })

  it('translates group keys and both sides of a comparison', () => {
    setLang('ru')
    const i = insight({
      code: 'slice_both',
      vars: {
        label: 'session',
        worst: 'New York',
        worst_net: -284,
        worst_wr: 0.39,
        worst_trades: 41,
        best: 'London',
        best_net: 218,
        best_wr: 0.44,
      },
    })
    expect(insightText(i)).toBe(
      'Сессия: Нью-Йорк даёт −284 (винрейт 39%, сделок 41), а Лондон — +218 (винрейт 44%).',
    )
  })
})
