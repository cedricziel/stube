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
export interface Pickup {
  title: string;
  start: Date;
  end: Date;
  moved: boolean;
}

function displayTitle(summary: string) {
  const prefix = Array.from(summary.slice(0, 241));
  return prefix.length > 120 ? prefix.slice(0, 119).join("") + "…" : summary;
}

export function expand(series: Series) {
  const calendar = ICAL.Component.fromString(series.ical);
  const master = calendar
    .getAllSubcomponents("vevent")
    .find((c) => c.hasProperty("rrule"));
  if (!master) throw new Error("Missing weekly event");
  const event = new ICAL.Event(master);
  // RFC 5545 DTEND fixes elapsed duration even when a clock changes mid-event.
  const duration = instant(event.endDate) - instant(event.startDate);
  const title = displayTitle(event.summary);
  const iterator = event.iterator();
  const rows: Pickup[] = [];
  const rule = master.getFirstPropertyValue("rrule");
  if (!(rule instanceof ICAL.Recur) || !rule.count || rule.count > 520)
    throw new Error("Unsupported series");
  for (let i = 0; i < rule.count; i++) {
    const original = iterator.next();
    const { item, startDate } = event.getOccurrenceDetails(original);
    const end = item.isRecurrenceException()
      ? new Date(instant(item.endDate) * 1000)
      : new Date((instant(startDate) + duration) * 1000);
    rows.push({
      title: item === event ? title : displayTitle(item.summary),
      start: new Date(instant(startDate) * 1000),
      end,
      moved: item.isRecurrenceException(),
    });
  }
  return rows;
}
