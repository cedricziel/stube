import { instant } from "./instant.ts";
import ICAL from "ical.js";
import { base } from "./agenda.ts";

const zones = {
  UTC: [
    "BEGIN:STANDARD",
    "DTSTART:19700101T000000",
    "TZOFFSETFROM:+0000",
    "TZOFFSETTO:+0000",
    "END:STANDARD",
  ],
  "Europe/Berlin": [
    "BEGIN:DAYLIGHT",
    "DTSTART:19960331T020000",
    "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU",
    "TZOFFSETFROM:+0100",
    "TZOFFSETTO:+0200",
    "END:DAYLIGHT",
    "BEGIN:STANDARD",
    "DTSTART:19961027T030000",
    "RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU",
    "TZOFFSETFROM:+0200",
    "TZOFFSETTO:+0100",
    "END:STANDARD",
  ],
  "America/New_York": [
    "BEGIN:DAYLIGHT",
    "DTSTART:20070311T020000",
    "RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU",
    "TZOFFSETFROM:-0500",
    "TZOFFSETTO:-0400",
    "END:DAYLIGHT",
    "BEGIN:STANDARD",
    "DTSTART:20071104T020000",
    "RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU",
    "TZOFFSETFROM:-0400",
    "TZOFFSETTO:-0500",
    "END:STANDARD",
  ],
};
export const options = Object.keys(zones).map((value) => ({
  value,
  label: value,
}));

export function stamp() {
  return (
    "DTSTAMP:" +
    new Date().toISOString().slice(0, 19).replaceAll(/[-:]/g, "") +
    "Z"
  );
}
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

export function create(
  title: string,
  zone: string,
  date: string,
  start: string,
  end: string,
  count: string,
) {
  const ms = Date.now().toString(16).padStart(12, "0");
  const id =
    ms.slice(0, 8) + "-" + ms.slice(8) + "-7" + crypto.randomUUID().slice(15);
  const summary = new ICAL.Property("summary");
  summary.setValue(title.trim());
  const day = date.replaceAll("-", "") + "T";
  const ical = [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//Stube//Calendar//EN",
    "BEGIN:VTIMEZONE",
    "TZID:" + zone,
    ...zones[zone as keyof typeof zones],
    "END:VTIMEZONE",
    "BEGIN:VEVENT",
    "UID:" + id,
    stamp(),
    "DTSTART;TZID=" + zone + ":" + day + start.replace(":", "") + "00",
    "DTEND;TZID=" + zone + ":" + day + end.replace(":", "") + "00",
    "RRULE:FREQ=WEEKLY;COUNT=" + count,
    ICAL.stringify.property(
      summary.toJSON() as unknown[],
      ICAL.design.icalendar,
      false,
    ),
    "END:VEVENT",
    "END:VCALENDAR",
    "",
  ].join("\r\n");
  return write(base + "/" + id, ical);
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
