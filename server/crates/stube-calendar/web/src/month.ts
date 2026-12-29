/** One day of an event, as the server answers it (`GET /api/calendar/v1/occurrences`). */
export interface Occurrence {
  id: string;
  /** The global ID of its calendar. */
  calendar: string;
  etag: string;
  title: string;
  place: string | null;
  /** A date, or a time with the offset in the zone that was asked for. */
  start: string;
  /** Not part of the event any more. */
  end: string;
  all_day: boolean;
  repeats: boolean;
  changed: boolean;
  recurrence_id: string | null;
  too_often: boolean;
}

/** Date arithmetic is done in UTC, where every day has 24 hours. */
const utc = (day: string) => new Date(day + "T00:00:00Z");
const iso = (date: Date) => date.toISOString().slice(0, 10);

export function addDays(day: string, days: number) {
  const date = utc(day);
  date.setUTCDate(date.getUTCDate() + days);
  return iso(date);
}

/** The same day in another month, or that month's last day. */
export function addMonths(day: string, months: number) {
  const date = utc(day);
  const wanted = date.getUTCDate();
  date.setUTCDate(1);
  date.setUTCMonth(date.getUTCMonth() + months + 1, 0);
  date.setUTCDate(Math.min(wanted, date.getUTCDate()));
  return iso(date);
}

/** Today in a time zone. */
export function today(timeZone: string) {
  const parts = new Intl.DateTimeFormat("en", {
    timeZone,
    calendar: "gregory",
    numberingSystem: "latn",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(new Date());
  const part = (type: string) =>
    parts.find((part) => part.type === type)?.value ?? "";
  return `${part("year")}-${part("month")}-${part("day")}`;
}

/** What the browser knows (CLDR), from 1 for Monday to 7 for Sunday. Not every browser does. */
interface WeekInfo {
  firstDay: number;
  weekend: number[];
}
const weekInfo = (locale: Intl.Locale) => {
  const known = locale as Intl.Locale & {
    getWeekInfo?: () => WeekInfo;
    weekInfo?: WeekInfo;
  };
  return known.getWeekInfo?.() ?? known.weekInfo;
};

/** The first day of the week where the person lives, 0 for Sunday to 6 for Saturday. */
export function weekStart(locale: string) {
  const info = new Intl.Locale(locale);
  const first = weekInfo(info)?.firstDay;
  if (first) return first % 7;
  // Browsers without week data (CLDR): most of the world starts on Monday.
  const region = info.maximize().region ?? "";
  if (/^(AE|AF|BH|DJ|DZ|EG|IQ|IR|JO|KW|LY|OM|QA|SD|SY)$/.test(region)) return 6;
  return /^(US|CA|MX|BR|CO|PE|VE|JP|KR|TW|HK|IN|PK|BD|ID|IL|PH|SA|SG|TH|ZA)$/.test(
    region,
  )
    ? 0
    : 1;
}

/** The days of the weekend where the person lives, 0 for Sunday to 6 for Saturday. */
export function weekend(locale: string) {
  const info = new Intl.Locale(locale);
  const days = weekInfo(info)?.weekend;
  if (days) return days.map((day) => day % 7);
  const region = info.maximize().region ?? "";
  return /^(BH|DZ|EG|IL|IQ|JO|KW|LY|OM|QA|SA|SD|SY|YE)$/.test(region)
    ? [5, 6]
    : [6, 0];
}

/** 0 for Sunday to 6 for Saturday. */
export const weekday = (day: string) => utc(day).getUTCDay();

/** The seven days of the week that a day is in. */
export function week(day: string, firstDay: number) {
  const start = addDays(day, -((weekday(day) - firstDay + 7) % 7));
  return Array.from({ length: 7 }, (_, n) => addDays(start, n));
}

/** Whole weeks that cover the month of a day. */
export function weeks(day: string, firstDay: number) {
  const first = day.slice(0, 8) + "01";
  const last = addDays(addMonths(first, 1), -1);
  const result: string[][] = [];
  for (let start = first; ; start = addDays(start, 7)) {
    const days = week(start, firstDay);
    if ((days[0] ?? start) > last) return result;
    result.push(days);
  }
}

/** The last day that an occurrence reaches into. */
export function lastDay({ all_day, start, end }: Occurrence) {
  const day = end.slice(0, 10);
  const over = all_day || end.slice(11, 19) === "00:00:00";
  const last = over ? addDays(day, -1) : day;
  return last < start.slice(0, 10) ? start.slice(0, 10) : last;
}

/** Each day in view with what happens on it. */
export function byDay(found: Occurrence[], from: string, to: string) {
  const days = new Map<string, Occurrence[]>();
  for (const occurrence of found) {
    const start = occurrence.start.slice(0, 10);
    let day = start < from ? from : start;
    // An event that repeats too often to list is shown once, where the view starts.
    const last = occurrence.too_often ? day : lastDay(occurrence);
    for (; day <= last && day < to; day = addDays(day, 1)) {
      const events = days.get(day);
      if (events) events.push(occurrence);
      else days.set(day, [occurrence]);
    }
  }
  return days;
}

/** Formats a calendar date, which has no time zone. */
export function dateFormat(
  locale: string,
  options: Intl.DateTimeFormatOptions,
) {
  const format = new Intl.DateTimeFormat(locale, {
    ...options,
    timeZone: "UTC",
  });
  return (day: string) => format.format(utc(day));
}

/** When an event is, in words for one of its days. A date stands with a time of another day. */
export function timeWords(locale: string, zone: string) {
  const clock = new Intl.DateTimeFormat(locale, {
    timeZone: zone,
    timeStyle: "short",
  });
  const date = dateFormat(locale, { day: "numeric", month: "short" });
  /** When the clocks go back, an hour comes twice. Its times say which one they mean. */
  const twice = (at: number, time: string) =>
    [-60, -30, 30, 60].some(
      (minutes) => clock.format(at + minutes * 60_000) === time,
    );
  function moment(value: string, day: string) {
    const at = Date.parse(value);
    const time = clock.format(at);
    const on = value.slice(0, 10);
    return (
      (on === day ? "" : `${date(on)}, `) +
      time +
      (twice(at, time) ? ` (UTC${value.slice(19)})` : "")
    );
  }
  return (event: Occurrence, day: string) => {
    if (event.too_often) return "Repeats too often to show";
    if (event.all_day) {
      const last = lastDay(event);
      return last === event.start
        ? "All day"
        : `All day · ${date(event.start)} – ${date(last)}`;
    }
    return event.start === event.end
      ? moment(event.start, day)
      : `${moment(event.start, day)} – ${moment(event.end, day)}`;
  };
}

/** The minutes since midnight by the clock of a time zone. */
export function clockMinutes(at: number, timeZone: string) {
  const parts = new Intl.DateTimeFormat("en", {
    timeZone,
    numberingSystem: "latn",
    hourCycle: "h23",
    hour: "2-digit",
    minute: "2-digit",
  }).formatToParts(at);
  const part = (type: string) =>
    Number(parts.find((part) => part.type === type)?.value ?? 0);
  return part("hour") * 60 + part("minute");
}

/** Two days and what is between them, such as "15 – 21 March 2027". */
export function rangeFormat(locale: string) {
  const format = new Intl.DateTimeFormat(locale, {
    dateStyle: "long",
    timeZone: "UTC",
  });
  return (from: string, to: string) => format.formatRange(utc(from), utc(to));
}

/** The days in view for a narrow window. The year is there when it is not the one of today. */
export function shortRange(locale: string, today: string) {
  const year = (day: string) => day.slice(0, 4);
  return (from: string, to: string) => {
    const near = [from, to].some((day) => year(day) === year(today));
    const options: Intl.DateTimeFormatOptions = {
      ...(from === to ? { weekday: "short" } : {}),
      day: "numeric",
      month: "short",
      ...(near ? {} : { year: "numeric" }),
      timeZone: "UTC",
    };
    const format = new Intl.DateTimeFormat(locale, options);
    // A range over New Year would name both years.
    return near && year(from) !== year(to)
      ? `${format.format(utc(from))} – ${format.format(utc(to))}`
      : format.formatRange(utc(from), utc(to));
  };
}

/**
 * A day with today and the number of its events, for the name of a button. When events are
 * missing, neither a number nor an empty day is a fact.
 */
export function dayWords(locale: string) {
  const long = dateFormat(locale, { dateStyle: "full" });
  return (
    day: string,
    today: string,
    events: Map<string, Occurrence[]> | undefined,
    incomplete: boolean,
  ) => {
    const count = events?.get(day)?.length ?? 0;
    const known = `${String(count)} ${count === 1 ? "event" : "events"}`;
    const none = incomplete ? "events may be missing" : "no events";
    return [
      long(day),
      ...(day === today ? ["today"] : []),
      ...(events
        ? [count === 0 ? none : incomplete ? `at least ${known}` : known]
        : []),
    ].join(", ");
  };
}
