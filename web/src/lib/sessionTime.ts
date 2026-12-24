/** Offset of an IANA zone from UTC at an instant, in milliseconds. */
function zoneOffset(zone: string, at: Date): number {
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone: zone,
    hourCycle: 'h23',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  }).formatToParts(at)
  const p: Record<string, number> = {}
  for (const part of parts) if (part.type !== 'literal') p[part.type] = Number(part.value)
  return Date.UTC(p.year, p.month - 1, p.day, p.hour, p.minute, p.second) - at.getTime()
}

/** An IANA zone's wall-clock hour on today's date, as an instant. */
function instantOfHour(zone: string, hour: number, base: Date): Date {
  const parts = new Intl.DateTimeFormat('en-US', {
    timeZone: zone,
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(base)
  const p: Record<string, number> = {}
  for (const part of parts) if (part.type !== 'literal') p[part.type] = Number(part.value)
  const naive = Date.UTC(p.year, p.month - 1, p.day, hour % 24) + (hour >= 24 ? 86_400_000 : 0)
  // A second pass settles the offset when the hour sits on a DST edge.
  const first = naive - zoneOffset(zone, new Date(naive))
  return new Date(naive - zoneOffset(zone, new Date(first)))
}

/** The instant a session's start or end hour falls on, for the current date. */
export function sessionStart(zone: string, hour: number, base = new Date()): Date {
  return instantOfHour(zone, hour, base)
}

/** Minutes from midnight of an instant in an IANA zone. */
export function minuteOfDay(at: Date, zone: string): number {
  const parts = new Intl.DateTimeFormat('en-GB', {
    timeZone: zone,
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }).formatToParts(at)
  const get = (type: string) => Number(parts.find((p) => p.type === type)?.value ?? 0)
  return (get('hour') % 24) * 60 + get('minute')
}

/** A session's start or end hour as a clock time in the display timezone. */
export function sessionClock(zone: string, hour: number, displayZone: string, base = new Date()): string {
  return new Intl.DateTimeFormat('en-GB', {
    timeZone: displayZone,
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  }).format(instantOfHour(zone, hour, base))
}
