import { addDays } from "./month.ts";

/** How the form ends. */
export type Result = "saved" | "closed" | "denied";

/** An event as `POST` takes it and every answer shows it. */
export interface Fields {
  calendar: string;
  title: string;
  start: Moment;
  end: Moment;
  repeat: Repeat | null;
  location: string | null;
  notes: string | null;
}
export interface Moment {
  date?: string;
  date_time?: string;
  time_zone?: string;
}
export const weekdays = ["mo", "tu", "we", "th", "fr", "sa", "su"] as const;
export type Weekday = (typeof weekdays)[number];
export type Frequency = "daily" | "weekly" | "monthly" | "yearly" | "custom";
export interface Repeat {
  frequency: Frequency;
  interval: number;
  weekdays?: Weekday[];
  until?: string;
  count?: number;
}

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
  location: string;
  notes: string;
}

export function emptyDraft(day: string, zone: string): Draft {
  return {
    title: "",
    allDay: false,
    startDay: day,
    startTime: "09:00",
    lastStart: [day, "09:00"],
    endDay: day,
    endTime: "10:00",
    zone,
    endZone: zone,
    repeat: "never",
    interval: "1",
    weekdays: [],
    ends: "never",
    until: "",
    count: "10",
    location: "",
    notes: "",
  };
}

export const weekday = (day: string): Weekday =>
  weekdays[(new Date(day + "T00:00:00Z").getUTCDay() + 6) % 7] ?? "mo";

/** Minutes on a clock, without a time zone. */
const minutes = (day: string, time: string) =>
  Date.parse(`${day}T${time}Z`) / 60_000;

/** The same event at another start: it stays as long as it was. */
export function movedTo(draft: Draft, day: string, time: string): Draft {
  const moved = { ...draft, startDay: day, startTime: time };
  const [from, to] = [minutes(...draft.lastStart), minutes(day, time)];
  // A date is not complete while it is typed.
  if (Number.isNaN(to)) return moved;
  moved.lastStart = [day, time];
  const end = minutes(draft.endDay, draft.endTime);
  if (draft.allDay || end >= from) {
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
  Record<"title" | "start" | "end" | "interval" | "until" | "count", string>
>;

const whole = (text: string, most: number) =>
  /^\d{1,5}$/.test(text.trim()) && Number(text) >= 1 && Number(text) <= most;

/** What a person has to correct before the server is asked. */
export function check(draft: Draft): Problems {
  const found: Problems = {};
  if (!draft.title.trim()) found.title = "Enter a title.";
  const start = draft.startDay && (draft.allDay || draft.startTime);
  const end = draft.endDay && (draft.allDay || draft.endTime);
  if (!start) found.start = "Enter when it starts.";
  if (!end) found.end = "Enter when it ends.";
  else if (start && draft.zone === draft.endZone) {
    const at = (day: string, time: string) => day + (draft.allDay ? "" : time);
    if (at(draft.endDay, draft.endTime) < at(draft.startDay, draft.startTime))
      found.end = "End after the start.";
  }
  if (draft.repeat !== "never" && draft.repeat !== "custom") {
    if (!whole(draft.interval, 999)) found.interval = "Enter 1 to 999.";
    if (draft.ends === "until" && !(draft.until >= draft.startDay))
      found.until = "Choose a date on or after the start.";
    if (draft.ends === "count" && !whole(draft.count, 9999))
      found.count = "Enter 1 to 9,999.";
  }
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
      draft.allDay ? addDays(draft.endDay, 1) : draft.endDay,
      draft.endTime,
      draft.endZone,
    ),
    repeat: repeatOf(draft),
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
    return `Months without a day ${String(day)} are left out.`;
  if (draft.repeat === "yearly" && draft.startDay.endsWith("-02-29"))
    return "Only leap years have February 29. Other years are left out.";
  return undefined;
}
