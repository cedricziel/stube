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
export interface Pickup {
  title: string;
  start: Date;
  end: Date;
  moved: boolean;
}

export function expand(series: Series) {
  const calendar = ICAL.Component.fromString(series.ical);
  const master = calendar
    .getAllSubcomponents("vevent")
    .find((c) => c.hasProperty("rrule"));
  if (!master) throw new Error("Missing weekly event");
  const event = new ICAL.Event(master);
  // RFC 5545 DTEND fixes elapsed duration even when a clock changes mid-event.
  const duration = event.endDate.toUnixTime() - event.startDate.toUnixTime();
  const iterator = event.iterator();
  const rows: Pickup[] = [];
  const rule = master.getFirstPropertyValue("rrule");
  if (!(rule instanceof ICAL.Recur) || !rule.count || rule.count > 520)
    throw new Error("Unsupported series");
  for (let i = 0; i < rule.count; i++) {
    const original = iterator.next();
    const { item, startDate } = event.getOccurrenceDetails(original);
    const end = item.isRecurrenceException()
      ? item.endDate.toJSDate()
      : new Date((startDate.toUnixTime() + duration) * 1000);
    rows.push({
      title: item.summary,
      start: startDate.toJSDate(),
      end,
      moved: item.isRecurrenceException(),
    });
  }
  return rows;
}
