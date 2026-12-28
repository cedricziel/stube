import { instant } from "./instant.ts";
import ICAL from "ical.js";
import { ProblemError, type ModuleContext } from "@stube/sdk";

export const base = "/api/calendar/v1/events";
export async function request(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
) {
  const response = await ctx.api.fetch(path, { ...init, signal: ctx.signal });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response)
    );
  return response;
}
export interface Series {
  ical: string;
  etag: string;
}
/** The event behind a row, as far as deleting it needs. */
export interface Target {
  title: string;
  path: string;
  etag: string;
  repeats: boolean;
}
export interface Pickup {
  title: string;
  start: Date;
  end: Date;
  moved: boolean;
  edit?: {
    series: Series;
    path: string;
    original: string;
    zone: string;
    date: string;
    start: string;
    end: string;
  };
}

function displayTitle(summary: string) {
  const prefix = Array.from(summary.slice(0, 241));
  return prefix.length > 120 ? prefix.slice(0, 119).join("") + "…" : summary;
}

const known = new Set(
  "uid dtstamp dtstart dtend summary sequence rrule recurrence-id".split(" "),
);

/** The series that this page can move: weekly, counted, nothing else to lose. */
function weekly(events: ICAL.Component[]) {
  const master = events.find((c) => c.hasProperty("rrule"));
  const rule = master?.getFirstPropertyValue("rrule");
  return rule instanceof ICAL.Recur &&
    /^FREQ=WEEKLY;COUNT=\d+$/.test(rule.toString()) &&
    rule.count &&
    rule.count <= 520 &&
    events.length <= 2 &&
    events.every(
      (c) =>
        c.getAllSubcomponents().length === 0 &&
        c.getAllProperties().every((p) => known.has(p.name)) &&
        c.getFirstProperty("dtstart")?.getParameter("tzid"),
    )
    ? { master, count: rule.count }
    : undefined;
}

/** The days of an event that this page can move. None for any other event. */
export function expand(series: Series, path: string) {
  const calendar = ICAL.Component.fromString(series.ical);
  const events = calendar.getAllSubcomponents("vevent");
  const plain = weekly(events);
  if (!plain) return [];
  const { master, count } = plain;
  const hasMove = events.length > 1;
  const event = new ICAL.Event(master);
  // RFC 5545 DTEND fixes elapsed duration even when a clock changes mid-event.
  const duration = instant(event.endDate) - instant(event.startDate);
  const title = displayTitle(event.summary);
  const iterator = event.iterator();
  const rows: Pickup[] = [];
  for (let i = 0; i < count; i++) {
    const original = iterator.next();
    const { item, startDate } = event.getOccurrenceDetails(original);
    const moved = item.isRecurrenceException();
    const finish = moved
      ? new Date(instant(item.endDate) * 1000)
      : new Date((instant(startDate) + duration) * 1000);
    const endDate =
      moved || i === 0
        ? item.endDate
        : ICAL.Time.fromJSDate(finish, true).convertToZone(startDate.zone);
    const start = startDate.toString(),
      end = endDate.toString();
    // ical.js reads a zone that the file does not define as "floating".
    const zone = item.component
      .getFirstProperty("dtstart")
      ?.getParameter("tzid");
    const editable =
      startDate.zone.tzid === zone &&
      item.endDate.zone.tzid === zone &&
      (!hasMove || moved) &&
      instant(endDate) * 1000 === finish.getTime() &&
      start.slice(0, 10) === end.slice(0, 10) &&
      !startDate.second &&
      !endDate.second;
    rows.push({
      title: item === event ? title : displayTitle(item.summary),
      start: new Date(instant(startDate) * 1000),
      end: finish,
      moved,
      ...(editable
        ? {
            edit: {
              path,
              series,
              original: original.toString(),
              zone,
              date: start.slice(0, 10),
              start: start.slice(11, 16),
              end: end.slice(11, 16),
            },
          }
        : {}),
    });
  }
  return rows;
}
