import { pct } from './format'
import { getLang, localeCode, translate } from './locale'
import type { Insight } from './types'

// Insights arrive as finished English sentences. For Russian they are rebuilt
// from `code` + `vars` so the numbers use the interface locale.
const num = (v: number, d = 0) =>
  v.toLocaleString(localeCode(getLang()), { minimumFractionDigits: d, maximumFractionDigits: d })

const n = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0)

// Matches the backend's fmt_signed0: always a sign, no decimals.
const signed0 = (v: number) => `${v < 0 ? '−' : '+'}${num(Math.abs(v))}`

const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

const LABELS: Record<string, string> = {
  session: 'сессия',
  direction: 'направление',
  weekday: 'день недели',
  setup: 'сетап',
}

/** Session, weekday and direction keys are UI words; setup/tag keys stay as typed. */
const groupKey = (label: string, value: unknown) => {
  const key = String(value ?? '')
  if (label === 'session' || label === 'weekday') return translate('ru', key)
  if (label === 'direction') return translate('ru', capitalize(key))
  return key
}

export function insightText(i: Insight): string {
  if (getLang() !== 'ru') return i.text
  const v = i.vars ?? {}
  const label = String(v.label ?? '')
  switch (i.code) {
    case 'slice_both':
      return `${
        translate('ru', capitalize(label))
      }: ${groupKey(label, v.worst)} даёт ${signed0(n(v.worst_net))} (винрейт ${pct(
        n(v.worst_wr),
      )}, сделок ${num(n(v.worst_trades))}), а ${groupKey(label, v.best)} — ${signed0(n(v.best_net))} (винрейт ${pct(
        n(v.best_wr),
      )}).`
    case 'slice_worst':
      return `${
        translate('ru', capitalize(label))
      }: ${groupKey(label, v.worst)} даёт ${signed0(n(v.net))} (${num(n(v.share))}% всех убытков; винрейт ${pct(
        n(v.wr),
      )}, сделок ${num(n(v.trades))}). Наименее плохой: ${groupKey(label, v.best)} — ${signed0(n(v.best_net))}.`
    case 'slice_best':
      return `Лучший ${LABELS[label] ?? label}: ${groupKey(label, v.key)} — ${signed0(n(v.net))} (винрейт ${pct(
        n(v.wr),
      )}, сделок ${num(n(v.trades))}).`
    case 'summary': {
      const pf = v.pf == null ? '' : `, профит-фактор ${num(n(v.pf), 2)}`
      const exp = v.exp == null ? '' : `, ожидание ${signed0(n(v.exp))}/сделку`
      return `Сделок: ${num(n(v.trades))}, винрейт ${pct(n(v.wr))}, результат ${signed0(n(v.net))}${pf}${exp}.`
    }
    case 'payoff_low':
      return `Средняя прибыль ${signed0(n(v.win))} против среднего убытка ${signed0(
        n(v.loss),
      )} (payoff ${num(n(v.payoff), 2)}). При таком соотношении нужен винрейт ${pct(
        n(v.breakeven),
      )}, чтобы выйти в ноль.`
    case 'payoff_high':
      return `В среднем прибыльные сделки в ${num(n(v.payoff), 1)}x больше убыточных.`
    case 'manual_exits':
      return `Прибыльные, закрытые вручную, дают в среднем ${num(n(v.manual), 2)}R; дошедшие до TP — ${num(
        n(v.tp),
        2,
      )}R. Ручных выходов: ${num(n(v.n))} — возможно, они теряют R.`
    case 'stop_share':
      return `${num(n(v.pct))}% сделок закрываются по стоп-лоссу. Проверьте, не стоят ли стопы на очевидных уровнях и не слишком ли ранние входы.`
    case 'capture':
      return `В среднем прибыльные сделки удерживают ${num(n(v.pct))}% лучшей открытой прибыли.`
    case 'hold_losers':
      return `Убыточные держатся ${num(n(v.loss))} мин против ${num(
        n(v.win),
      )} мин у прибыльных — раньше закрывать убытки было бы полезнее.`
    case 'tagged':
      return `Сделки с тегом «${String(v.key ?? '')}» (${translate('ru', capitalize(String(v.by ?? '')))}): сделок ${num(
        n(v.trades),
      )}, результат ${signed0(n(v.net))}, винрейт ${pct(n(v.wr))}.`
    case 'biggest_leak':
      return `${groupKey('', v.worst)} — главный источник убытков: ${signed0(n(v.net))} (сделок ${num(
        n(v.trades),
      )}); ${groupKey('', v.best)} — лучший: ${signed0(n(v.best_net))}.`
    default:
      return i.text
  }
}
