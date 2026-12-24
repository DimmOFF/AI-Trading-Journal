import type { Direction } from './types'

/**
 * The edges of the trade box: what the trade actually reached by its close.
 * An open trade keeps the planned target, and a losing close leaves no profit zone.
 */
export function tradeZone(
  direction: Direction,
  entry: number,
  sl: number,
  tp: number | null,
  exit: number | null,
): { gain: number | null; stop: number } {
  const long = direction === 'long'
  const end = exit ?? tp
  const gain = end !== null && (long ? end > entry : end < entry) ? end : null
  // A close past the stop widens the risk zone to the real loss.
  const stop = long ? Math.min(sl, exit ?? sl) : Math.max(sl, exit ?? sl)
  return { gain, stop }
}
