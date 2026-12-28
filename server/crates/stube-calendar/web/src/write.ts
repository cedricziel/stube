import { instant } from "./instant.ts";
import ICAL from "ical.js";

export function write(path: string, ical: string, etag?: string) {
  const positiveDuration = ICAL.Component.fromString(ical)
    .getAllSubcomponents("vevent")
    .every((component) => {
      const event = new ICAL.Event(component);
      return instant(event.endDate) > instant(event.startDate);
    });
  return {
    positiveDuration,
    path,
    init: {
      method: "PUT",
      headers: {
        "Content-Type": "application/json",
        "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
        ...(etag ? { "If-Match": etag } : {}),
      },
      body: JSON.stringify({ ical }),
    },
  };
}

export function move(
  edit: NonNullable<import("./agenda.ts").Pickup["edit"]>,
  date: string,
  start: string,
  end: string,
) {
  const calendar = ICAL.Component.fromString(edit.series.ical);
  const events = calendar.getAllSubcomponents("vevent");
  const previous = events.find((c) => c.hasProperty("recurrence-id"));
  const source = previous ?? events.find((c) => c.hasProperty("rrule"));
  if (!source) throw new Error("Missing occurrence");
  const detached = ICAL.Component.fromString(source.toString());
  detached.removeProperty("rrule");
  const event = new ICAL.Event(detached);
  event.sequence = (event.sequence || 0) + 1;
  const time = (name: string, value: string) => {
    const t = ICAL.Time.fromDateTimeString(value);
    const prop = detached.updatePropertyWithValue(name, t);
    prop.setParameter("tzid", edit.zone);
  };
  time("dtstart", date + "T" + start + ":00");
  time("dtend", date + "T" + end + ":00");
  if (!previous) {
    const prop = detached.addPropertyWithValue(
      "recurrence-id",
      ICAL.Time.fromDateTimeString(edit.original),
    );
    prop.setParameter("tzid", edit.zone);
  } else calendar.removeSubcomponent(previous);
  detached.updatePropertyWithValue(
    "dtstamp",
    ICAL.Time.fromJSDate(new Date(), true),
  );
  calendar.addSubcomponent(detached);
  return write(edit.path, calendar.toString() + "\r\n", edit.series.etag);
}
