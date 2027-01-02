import type { Schemas } from "./client.ts";
import {
  inWords as reminderWords,
  linesOf,
  wantedOf,
  wrongLines,
  type DraftReminder,
} from "./reminders.ts";
import { addDays, clockMinutes, dateFormat, today } from "./month.ts";
import { texts } from "./texts/index.ts";

/** How the form ends. */
export type Result =
  "saved" | "moved" | "deleted" | "imported" | "closed" | "gone" | "denied";

/** An event as `POST` takes it and every answer shows it. */
export type Fields = Schemas["CalendarEventFields"];
export type Moment = Schemas["CalendarMoment"];
export type Repeat = Schemas["CalendarRepeat"];
export type Frequency = Schemas["CalendarFrequency"];
export type Weekday = Schemas["CalendarWeekday"];
export const weekdays = [
  "mo",
  "tu",
  "we",
  "th",
  "fr",
  "sa",
  "su",
] as const satisfies Weekday[];

/** What the form holds: text as it is typed, and an all-day end as its last day. */
export interface Draft {
  title: string;
  allDay: boolean;
  startDay: string;
  startTime: string;
  /** The last start that was complete. */
  lastStart: [day: string, time: string];
  endDay: string;
  endTime: string;
  /** None for a time that is the same wherever the reader is. */
  zone: string | undefined;
  endZone: string | undefined;
  repeat: "never" | Frequency;
  interval: string;
  weekdays: Weekday[];
  ends: "never" | "until" | "count";
  until: string;
  count: string;
  /** At least one line to choose in. */
  reminders: DraftReminder[];
  location: string;
  notes: string;
}

/** When a new event starts on a day: today at the next full hour, but not tomorrow. */
export function startOn(day: string, zone: string) {
  if (day !== today(zone)) return "09:00";
  const next = Math.floor(clockMinutes(Date.now(), zone) / 60) + 1;
  return `${String(Math.min(next, 23)).padStart(2, "0")}:00`;
}

/** A new event of one hour. */
export function emptyDraft(day: string, zone: string, start = "09:00"): Draft {
  const from = shown(Date.parse(`${day}T${start}:00Z`), zone);
  const [startDay, startTime] = from;
  const [endDay, endTime] = shown(
    Date.parse(`${startDay}T${startTime}Z`) + 3_600_000,
    zone,
  );
  return {
    title: "",
    allDay: false,
    startDay,
    startTime,
    lastStart: from,
    endDay,
    endTime,
    zone,
    endZone: zone,
    repeat: "never",
    interval: "1",
    weekdays: [],
    ends: "never",
    until: "",
    count: "10",
    reminders: linesOf(),
    location: "",
    notes: "",
  };
}

/** An event that is there already, as the form shows it. */
export function draftOf(event: Fields, zone: string): Draft {
  const { start, end, repeat } = event;
  const allDay = !!start.date;
  // Seconds only when there are any.
  const clock = (moment: Moment, other: string) =>
    moment.date_time?.slice(11).replace(/:00$/, "") ?? other;
  const day = start.date ?? start.date_time?.slice(0, 10) ?? "";
  const startTime = clock(start, "09:00");
  const empty = emptyDraft(day, zone);
  return {
    ...empty,
    title: event.title,
    allDay,
    startTime,
    lastStart: [day, startTime],
    // Other programs also write an all-day end that is the start.
    endDay: end.date
      ? ([day, addDays(end.date, -1)].sort()[1] ?? day)
      : (end.date_time ?? "").slice(0, 10),
    endTime: clock(end, "10:00"),
    zone: allDay ? zone : (start.time_zone ?? undefined),
    endZone: allDay ? zone : (end.time_zone ?? undefined),
    repeat: repeat?.frequency ?? "never",
    interval: String(repeat?.interval ?? 1),
    weekdays: repeat?.weekdays ?? [],
    ends: repeat?.until ? "until" : repeat?.count ? "count" : "never",
    until: repeat?.until ?? "",
    count: String(repeat?.count ?? 10),
    reminders: linesOf(event.reminders),
    location: event.location ?? "",
    notes: event.notes ?? "",
  };
}

export const weekday = (day: string): Weekday =>
  weekdays[(new Date(day + "T00:00:00Z").getUTCDay() + 6) % 7] ?? "mo";

/** A whole date in the years that an event can be in. One that is being typed is not. */
function known(day: string) {
  const date = new Date(day + "T00:00:00Z");
  return (
    !Number.isNaN(date.getTime()) &&
    date.toISOString().slice(0, 10) === day &&
    day >= "1800-01-01" &&
    day <= "2200-12-31"
  );
}

/** Minutes on a clock, without a time zone. */
const minutes = (day: string, time: string) =>
  Date.parse(`${day}T${time}Z`) / 60_000;

/** The same event at another start: it stays as long as it was. */
export function movedTo(draft: Draft, day: string, time: string): Draft {
  const moved = { ...draft, startDay: day, startTime: time };
  const [from, to] = [minutes(...draft.lastStart), minutes(day, time)];
  // A date is not complete while it is typed.
  if (!known(day) || Number.isNaN(to)) return moved;
  moved.lastStart = [day, time];
  const end = minutes(draft.endDay, draft.endTime);
  if (
    known(draft.endDay) &&
    (draft.allDay ? !Number.isNaN(end) : end >= from)
  ) {
    const [endDay = day, clock = ""] = new Date((end + to - from) * 60_000)
      .toISOString()
      .split("T");
    moved.endDay = endDay;
    moved.endTime = clock.slice(0, draft.endTime.length);
  }
  return moved;
}

/** The days of a weekly event, in order. One day alone follows the start. */
export function chosenDays(draft: Draft): Weekday[] {
  const start = weekday(draft.startDay);
  return weekdays.filter(
    (day) =>
      day === start ||
      (draft.weekdays.length > 1 && draft.weekdays.includes(day)),
  );
}

export type Problems = Partial<
  Record<
    "title" | "start" | "end" | "repeat" | "interval" | "until" | "count",
    string
  >
> & {
  /** By line. */
  reminders?: (string | undefined)[];
};

const whole = (text: string, most: number) =>
  /^\d{1,5}$/.test(text.trim()) && Number(text) >= 1 && Number(text) <= most;

/** What is wrong with a date, and with its time unless there is none. */
const incomplete = (day: string, time: string | undefined, enter: string) =>
  !day || time === "" ? enter : known(day) ? undefined : texts().wrong.years;

/**
 * What a person has to correct before the server is asked. Other programs may have stored
 * what this form would not, so only what the person changed `before` is checked.
 */
export function check(draft: Draft, before?: Draft): Problems {
  const t = texts().wrong;
  const found: Problems = {};
  const changes = before ? changesOf(before, draft) : fieldsOf(draft);
  if ("title" in changes && !draft.title.trim()) found.title = t.title;
  if (changes.start ?? changes.end) {
    const time = (text: string) => (draft.allDay ? undefined : text);
    const start = incomplete(draft.startDay, time(draft.startTime), t.start);
    const end = incomplete(draft.endDay, time(draft.endTime), t.end);
    if (start) found.start = start;
    if (end) found.end = end;
    else if (!start && draft.zone === draft.endZone) {
      const at = (day: string, time: string) =>
        day + (draft.allDay ? "" : time);
      if (at(draft.endDay, draft.endTime) < at(draft.startDay, draft.startTime))
        found.end = t.endFirst;
    }
  }
  if (changes.repeat && draft.repeat !== "custom") {
    if (!whole(draft.interval, 999)) found.interval = t.interval;
    if (
      draft.ends === "until" &&
      !(known(draft.until) && draft.until >= draft.startDay)
    )
      found.until = t.until;
    if (draft.ends === "count" && !whole(draft.count, 9999))
      found.count = t.count;
  }
  const lines = wrongLines(
    draft.reminders,
    draft.allDay,
    before?.allDay ?? draft.allDay,
  );
  if (lines.some(Boolean)) found.reminders = lines;
  return found;
}

export function fieldsOf(draft: Draft): Omit<Fields, "calendar"> {
  const moment = (day: string, time: string, zone: string | undefined) =>
    draft.allDay
      ? { date: day }
      : {
          date_time: `${day}T${time.length === 5 ? time + ":00" : time}`,
          ...(zone ? { time_zone: zone } : {}),
        };
  return {
    title: draft.title.trim(),
    start: moment(draft.startDay, draft.startTime, draft.zone),
    end: moment(
      draft.allDay && known(draft.endDay)
        ? addDays(draft.endDay, 1)
        : draft.endDay,
      draft.endTime,
      draft.endZone,
    ),
    repeat: repeatOf(draft),
    reminders: wantedOf(draft.reminders),
    location: draft.location.trim() || null,
    notes: draft.notes.trim() || null,
  };
}

function repeatOf(draft: Draft): Repeat | null {
  if (draft.repeat === "never") return null;
  if (draft.repeat === "custom") return { frequency: "custom", interval: 1 };
  return {
    frequency: draft.repeat,
    interval: Number(draft.interval),
    ...(draft.repeat === "weekly" ? { weekdays: chosenDays(draft) } : {}),
    ...(draft.ends === "until" ? { until: draft.until } : {}),
    ...(draft.ends === "count" ? { count: Number(draft.count) } : {}),
  };
}

/** What a person should know about a date that some months or years do not have. */
export function missingDates(draft: Draft): string | undefined {
  const day = Number(draft.startDay.slice(8));
  if (draft.repeat === "monthly" && day > 28)
    return texts().repeat.shortMonths(day);
  if (draft.repeat === "yearly" && draft.startDay.endsWith("-02-29"))
    return texts().repeat.leapYears;
  return undefined;
}

type Changes = Partial<Omit<Fields, "calendar">>;

/** What the person changed. Everything else stays with the server as it is. */
export function changesOf(before: Draft, after: Draft): Changes {
  const [old, now] = [fieldsOf(before), fieldsOf(after)];
  const same = (key: keyof Changes) =>
    JSON.stringify(old[key]) === JSON.stringify(now[key]);
  const changes = Object.fromEntries(
    Object.entries(now).filter(([key]) => !same(key as keyof Changes)),
  ) as Changes;
  // An event that starts at another time ends when the form says.
  return changes.start ? { ...changes, end: now.end } : changes;
}

/** Changes in words, for a person who has to make them again. */
export function inWords(
  before: Draft,
  after: Draft,
  locale: string,
  /** For a rule that the form cannot show. */
  custom = texts().repeat.before,
): [string, string][] {
  const { fields: t, repeat: r } = texts();
  const changes = changesOf(before, after);
  const date = (day: string) =>
    known(day) ? dateFormat(locale, { dateStyle: "long" })(day) : day || t.none;
  const moment = (day: string, time: string) =>
    after.allDay ? date(day) : `${date(day)}, ${time}`;
  const named = dateFormat(locale, { weekday: "long" });
  const repeat = (repeat: Repeat | null | undefined) => {
    if (!repeat) return r.never;
    const { frequency, interval, weekdays: days, until, count } = repeat;
    if (frequency === "custom") return custom;
    return [
      interval === 1 ? r[frequency] : r.every(after.interval, frequency),
      ...(days?.length
        ? [r.on(days.map((day) => named(onDay(day))).join(", "))]
        : []),
      ...(until ? [r.until(date(until))] : []),
      ...(count ? [r.times(count)] : []),
    ].join(", ");
  };
  const { title, start, end, reminders, location, notes } = changes;
  const words: [string, string][] = [];
  if (title !== undefined) words.push([t.title, title]);
  if (start) words.push([t.starts, moment(after.startDay, after.startTime)]);
  if (end) words.push([t.ends, moment(after.endDay, after.endTime)]);
  if (
    !after.allDay &&
    (after.zone !== before.zone || after.endZone !== before.endZone)
  )
    words.push([
      t.timeZone,
      [...new Set([after.zone, after.endZone])].map(zoneName).join(", "),
    ]);
  if ("repeat" in changes) words.push([t.repeats, repeat(changes.repeat)]);
  if (reminders) {
    const lines = after.reminders.flatMap(({ minutes }) =>
      minutes === undefined
        ? []
        : [reminderWords(minutes, after.allDay, locale)],
    );
    words.push([t.reminders, lines.join(", ") || t.none]);
  }
  if (location !== undefined) words.push([t.place, location ?? t.none]);
  if (notes !== undefined) words.push([t.notes, notes ?? t.none]);
  return words;
}

/**
 * When an event is by the clocks of this device, and what else to know about that: that it has
 * no times, or what the clocks of its own time zone show when they differ.
 */
export function whenWords(
  { start, end }: Pick<Fields, "start" | "end">,
  locale: string,
  device: string,
): [when: string, note?: string] {
  const t = texts();
  const range = (from: number, to: number, timeZone: string, times = true) => {
    const format = new Intl.DateTimeFormat(locale, {
      dateStyle: "full",
      ...(times ? { timeStyle: "short" } : {}),
      timeZone,
    });
    return to > from ? format.formatRange(from, to) : format.format(from);
  };
  const wall = ({ date, date_time }: Moment) =>
    Date.parse(date ? `${date}T00:00:00Z` : `${date_time ?? ""}Z`);
  const [from, to] = [wall(start), wall(end)];
  // The end of whole days is the day after the last one.
  if (start.date)
    return [range(from, to - 86_400_000, "UTC", false), t.time.allDay];
  const theirs = start.time_zone;
  // The same time everywhere.
  if (!theirs) return [range(from, to, "UTC")];
  const ends = end.time_zone ?? theirs;
  const zones =
    ends === theirs
      ? t.fields.zoneTime(zoneName(theirs))
      : t.fields.twoZones(zoneName(theirs), zoneName(ends));
  const own = `${range(from, to, "UTC")} (${zones})`;
  try {
    const at = [instant(from, theirs), instant(to, ends)] as const;
    const here = range(...at, device);
    const same = clocks(at[0], device) === from && clocks(at[1], device) === to;
    return same ? [here] : [here, own];
  } catch {
    // Another app may have named a zone that only it or the file knows.
    return [own];
  }
}

/** Some date on a day of the week: 2027-03-01 is a Monday. */
export const onDay = (day: Weekday) =>
  `2027-03-0${String(weekdays.indexOf(day) + 1)}`;

export const zoneName = (zone: string | undefined) =>
  zone?.replaceAll("_", " ") ?? texts().fields.everywhere;

/** What the clocks of a zone show, in milliseconds as if they were in UTC. */
function clocks(at: number, timeZone: string) {
  const text = new Date(at).toLocaleString("sv-SE", { timeZone });
  return Date.parse(text.replace(" ", "T") + "Z");
}

/** When the clocks of a zone show a time, which is given as if it were in UTC. */
function instant(time: number, timeZone: string) {
  let at = time;
  // Twice, for a time next to a change of the clocks.
  for (let n = 0; n < 2; n++) at += time - clocks(at, timeZone);
  return at;
}

/** A day and a time. One that the clocks skip in spring is as much later as they skip. */
function shown(time: number, timeZone: string): [string, string] {
  const skipped = Math.abs(clocks(instant(time, timeZone), timeZone) - time);
  const there = new Date(time + skipped).toISOString();
  return [there.slice(0, 10), there.slice(11, 16)];
}

/** The day that a draft starts on by the clocks of this device. */
export function dayAt(draft: Draft, device: string) {
  const start = Date.parse(`${draft.startDay}T${draft.startTime}Z`);
  if (draft.allDay || !draft.zone || Number.isNaN(start)) return draft.startDay;
  try {
    const at = instant(start, draft.zone);
    return new Date(clocks(at, device)).toISOString().slice(0, 10);
  } catch {
    // Another app may have named a zone that only it or the file knows.
    return draft.startDay;
  }
}
