import { money, pct } from './format'
import { getLang, localeCode, translate } from './locale'
import type { Flag } from './types'

// The backend writes the English text; Russian is rebuilt here so the numbers
// follow the interface locale (comma decimals, grouped thousands).
const num = (v: number, d = 0) =>
  v.toLocaleString(localeCode(getLang()), { minimumFractionDigits: d, maximumFractionDigits: d })

const n = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0)

const ru = (key: string, vars?: Record<string, string | number>) => translate('ru', key, vars)

export function flagTitle(f: Flag): string {
  if (getLang() !== 'ru') return f.title
  const extra = f.extra ?? {}
  switch (f.code) {
    case 'revenge_trading':
      return ru('Re-entering quickly after losses')
    case 'overtrading':
      return extra.limit == null ? f.title : ru('More than {limit} trades a day', { limit: num(n(extra.limit)) })
    case 'no_stop_loss':
      return ru('Trades with no stop-loss at all')
    case 'late_stop':
      return ru('Stop-loss added after entry')
    case 'stop_widened':
      return ru('Stop-loss moved further away on losers')
    case 'loss_beyond_plan':
      return ru('Losses bigger than the planned risk')
    case 'holding_losers':
      return ru('Holding losers longer than winners')
    case 'early_exits':
      return ru('Cutting winners early')
    case 'size_up_after_loss':
      return ru('Sizing up after a loss')
    case 'weak_session':
      return ru('Losing session: {key}', { key: translate('ru', String(extra.key ?? '')) })
    case 'weak_weekday':
      return ru('Losing day: {key}', { key: translate('ru', String(extra.key ?? '')) })
    case 'loss_streak':
      return ru('Long losing streak')
    default:
      return f.title
  }
}

export function flagDescription(f: Flag): string {
  if (getLang() !== 'ru') return f.description
  const extra = f.extra ?? {}
  const net = money(f.cost)
  switch (f.code) {
    case 'revenge_trading':
      return ru(
        '{n} trades opened within {minutes} min of a losing close ({bigger} with bigger size). Win rate {wr}, net {net}.',
        {
          n: f.count,
          minutes: num(n(extra.minutes)),
          bigger: num(n(extra.bigger_size)),
          wr: pct(n(extra.win_rate)),
          net,
        },
      )
    case 'overtrading':
      return ru(
        '{days} day(s) above your {limit}-trade limit. The {excess} trades past the limit netted {net}.',
        {
          days: Array.isArray(extra.days) ? extra.days.length : 0,
          limit: num(n(extra.limit)),
          excess: f.count,
          net,
        },
      )
    case 'no_stop_loss':
      return ru('{n} trades never had a stop-loss, net {net}. Largest loss among them: {worst}.', {
        n: f.count,
        net,
        worst: money(n(extra.worst), { decimals: 2 }),
      })
    case 'late_stop': {
      const delay =
        extra.median_delay_seconds == null
          ? ''
          : ` ${ru('The stop came a median {minutes} min after entry.', {
              minutes: num(n(extra.median_delay_seconds) / 60),
            })}`
      return ru(
        '{n} of {total} trades were opened without a stop on the order; the stop was set afterwards. Until then the position is unprotected against a fast move. These trades netted {net}.',
        { n: f.count, total: num(n(extra.total)), net },
      ) + delay
    }
    case 'stop_widened':
      return ru(
        'On {n} losing trade(s) the stop was moved away from entry, turning planned losses into bigger ones (net {net}).',
        { n: f.count, net },
      )
    case 'loss_beyond_plan':
      return ru(
        '{n} trades lost more than 1.2R (worst {worst}R). Losing only 1R on them would have saved {saved}.',
        {
          n: f.count,
          worst: money(n(extra.worst_r), { decimals: 1 }),
          saved: money(Math.abs(f.cost), { sign: false, decimals: 2 }),
        },
      )
    case 'holding_losers': {
      const win = n(extra.avg_hold_win_min)
      const loss = n(extra.avg_hold_loss_min)
      return ru(
        'Losers are held {loss} min on average vs {win} min for winners ({ratio}x). Losers held longer than your average winner add up to {net}.',
        { loss: num(loss), win: num(win), ratio: num(win ? loss / win : 0, 1), net },
      )
    }
    case 'early_exits':
      return ru(
        '{n} winners kept less than {capture}% of their best open profit. About {left} was left on the table at the peak.',
        {
          n: f.count,
          capture: num(n(extra.capture) * 100),
          left: money(n(extra.left_on_table), { sign: false, decimals: 2 }),
        },
      )
    case 'size_up_after_loss':
      return ru(
        '{n} time(s) the trade right after a loss on the same day was over 1.5x your usual size, net {net}.',
        { n: f.count, net },
      )
    case 'weak_session':
    case 'weak_weekday': {
      const stats = (extra.stats ?? {}) as Record<string, unknown>
      return ru('{key}: {trades} trades, win rate {wr} (overall {overall}), net {net}.', {
        key: translate('ru', String(extra.key ?? '')),
        trades: num(n(stats.trades)),
        wr: pct(n(stats.win_rate)),
        overall: pct(n(extra.overall_win_rate)),
        net,
      })
    }
    case 'loss_streak':
      return ru(
        'Longest losing streak: {n} trades in a row. Consider a stop-trading rule after 3 straight losses.',
        { n: num(n(extra.streak)) },
      )
    default:
      return f.description
  }
}
