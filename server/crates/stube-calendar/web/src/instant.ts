import type ICAL from "ical.js";

// ical.js exposes each expanded VTIMEZONE transition in UTC, with offsets in seconds.
interface Transition {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
  prevUtcOffset: number;
  utcOffset: number;
}

export function instant(time: ICAL.Time) {
  const seconds = time.toUnixTime();
  const wall = seconds + time.utcOffset();
  // RFC 5545 §3.3.5 uses the earlier offset throughout a gap or repeated interval.
  for (const change of time.zone.changes as Transition[]) {
    if (Math.abs(change.year - time.year) > 1) continue;
    const at =
      Date.UTC(
        change.year,
        change.month - 1,
        change.day,
        change.hour,
        change.minute,
        change.second,
      ) / 1000;
    const before = at + change.prevUtcOffset,
      after = at + change.utcOffset;
    if (wall >= Math.min(before, after) && wall < Math.max(before, after))
      return wall - change.prevUtcOffset;
  }
  return seconds;
}
