import type { Schemas } from "./client.ts";
import { texts } from "./texts/index.ts";

type Reminder = Schemas["CalendarReminder"];

/** A line of the form. One without `minutes` is no reminder. */
export interface DraftReminder {
  /** Its place in the stored event. None for a new one. */
  id?: number;
  /** When it rings in the stored event, as `minutes` says it. */
  was?: number | null;
  /** Minutes before the start. Null for a time that only the app that set it can say. */
  minutes?: number | null;
}

/** The most that a person can add. */
export const MOST = 5;
const DAY = 24 * 60;
/** What the form offers for an event with a time, and for whole days, which start at midnight. */
export const offered = {
  timed: [0, 10, 60, DAY],
  allDay: [-9 * 60, 15 * 60, 7 * DAY - 9 * 60],
};

/** The lines for the reminders of an event. There is always one to choose in. */
export function linesOf(reminders: Reminder[] = []): DraftReminder[] {
  const lines = reminders.map(({ id, minutes_before_start: minutes = null }) => ({
    ...(typeof id === "number" ? { id } : {}),
    was: minutes,
    minutes,
  }));
  return lines.length ? lines : [{}];
}

/** What the server is told: the whole list. One without a time stays as it is. */
export const wantedOf = (lines: DraftReminder[]): Reminder[] =>
  lines.flatMap(({ id, was, minutes }): Reminder[] => {
    if (minutes === undefined) return [];
    if (id !== undefined && minutes === was) return [{ id }];
    // An alarm that has no such time may be an email. The new one is one that rings.
    return id === undefined || was === null
      ? [{ minutes_before_start: minutes }]
      : [{ id, minutes_before_start: minutes }];
  });

/** What is wrong with each line that the person or a change of the event made differ. */
export function wrongLines(
  lines: DraftReminder[],
  allDay: boolean,
  wasAllDay: boolean,
): (string | undefined)[] {
  return lines.map(({ was, minutes }, n) => {
    const stays = minutes === was && allDay === wasAllDay;
    if (typeof minutes !== "number" || stays) return undefined;
    if (!allDay && minutes < 0)
      return texts().wrong.reminderLate;
    const twice = lines.some(
      (other, at) =>
        at !== n &&
        other.minutes === minutes &&
        // Of two new ones, the second is wrong.
        (at < n || other.minutes === other.was),
    );
    return twice && minutes !== was
      ? texts().wrong.reminderTwice
      : undefined;
  });
}

/** What a time before the start is counted in. */
export type Span = "week" | "day" | "hour" | "minute";

function span(minutes: number): [count: number, unit: Span] {
  if (minutes % (7 * DAY) === 0) return [minutes / (7 * DAY), "week"];
  if (minutes % DAY === 0) return [minutes / DAY, "day"];
  if (minutes % 60 === 0) return [minutes / 60, "hour"];
  return [minutes, "minute"];
}

/** When a reminder rings. */
export function inWords(minutes: number | null, allDay: boolean, locale: string) {
  const t = texts().reminders;
  if (minutes === null) return t.otherApp;
  if (allDay) {
    const clock = ((-minutes % DAY) + DAY) % DAY;
    const days = minutes + clock;
    const time = new Intl.DateTimeFormat(locale, {
      timeStyle: "short",
      timeZone: "UTC",
    }).format(clock * 60_000);
    if (days === 0) return t.onDay(time);
    return days < 0
      ? t.dayAfter(...span(-days), time)
      : t.dayBefore(...span(days), time);
  }
  if (minutes === 0) return t.atStart;
  return minutes < 0
    ? t.after(...span(-minutes))
    : t.before(...span(minutes));
}
