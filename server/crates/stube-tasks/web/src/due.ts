/** How far from today a date is still told without its year. */
const SOON = 6 * 7;

export interface Due {
  text: string;
  tone?: "overdue" | "today";
}

/** A day given as `2026-12-31`, as somebody in `zone` would say it at `now`. */
export function due(
  stored: string,
  now: Date,
  zone: string,
  locale: string,
  words: { overdue: string; today: string; tomorrow: string },
): Due {
  // Swedish writes a day as `2026-12-31`.
  const today = new Intl.DateTimeFormat("sv-SE", { timeZone: zone }).format(
    now,
  );
  const at = Date.parse(stored);
  const days = (at - Date.parse(today)) / 86_400_000;
  if (days === 0) return { text: words.today, tone: "today" };
  if (days === 1) return { text: words.tomorrow };
  const near =
    Math.abs(days) <= SOON || stored.slice(0, 4) === today.slice(0, 4);
  const date = new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    ...(near ? {} : { year: "numeric" }),
    timeZone: "UTC",
  }).format(at);
  return days < 0
    ? { text: `${words.overdue} · ${date}`, tone: "overdue" }
    : { text: date };
}
