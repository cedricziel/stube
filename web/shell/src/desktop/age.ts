import { texts } from "../texts/index.ts";

const DAY = 86_400_000;

/** How long ago, as Hub says it; the date for a week or more, or for a time still to come. */
export function age(at: Date, now: Date, locale: string): string {
  const t = texts().home.age;
  const gap = now.getTime() - at.getTime();
  if (gap >= 0 && gap < 7 * DAY) {
    if (gap < 60_000) return t.now;
    if (gap < 3_600_000) return t.minutes(Math.floor(gap / 60_000));
    if (gap < DAY) return t.hours(Math.floor(gap / 3_600_000));
    return t.days(Math.floor(gap / DAY));
  }
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    ...(at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  }).format(at);
}
