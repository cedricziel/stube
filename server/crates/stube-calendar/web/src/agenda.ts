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
  const iterator = event.iterator();
  const rows: Pickup[] = [];
  const rule = master.getFirstPropertyValue("rrule");
  if (!(rule instanceof ICAL.Recur) || !rule.count || rule.count > 520)
    throw new Error("Unsupported series");
  for (let i = 0; i < rule.count; i++) {
    const original = iterator.next();
    const { item, startDate, endDate } = event.getOccurrenceDetails(original);
    rows.push({
      title: item.summary,
      start: startDate.toJSDate(),
      end: endDate.toJSDate(),
      moved: item.isRecurrenceException(),
    });
  }
  return rows;
}
