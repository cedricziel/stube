/// <reference types="vite/client" />
import { expect, test } from "vitest";
import pickup from "../../../../../docs/calendar/pickup.ics?raw";
import birthday from "../../../../../docs/calendar/samples/birthday.ics?raw";
import changed from "../../../../../docs/calendar/samples/weekly-changed.ics?raw";
import { expand } from "../src/agenda.ts";

function days(ical: string) {
  return expand({ ical, etag: '"rev"' }, "/events/id");
}

test("moves days of plain weekly events only", () => {
  expect(days(pickup).map((day) => day.edit?.date)).toEqual([
    "2027-03-21",
    "2027-03-28",
    "2027-04-04",
  ]);
  for (const other of [birthday, changed]) expect(days(other)).toEqual([]);
});

test("keeps embedded offsets independent for the same TZID", () => {
  const shifted = pickup
    .replaceAll("+0100", "+0400")
    .replaceAll("+0200", "+0500");
  for (const ical of [shifted, pickup, shifted])
    expect(days(ical)[0]?.start.toISOString()).toBe(
      `2027-03-21T0${ical === shifted ? "5" : "8"}:00:00.000Z`,
    );
});

test.each([
  ["20270328", "T013000", "T033000", "2027-03-28T00:30", "2027-03-28T01:30"],
  ["20271031", "T013000", "T033000", "2027-10-30T23:30", "2027-10-31T02:30"],
  // A missing or repeated time counts with the offset before the change.
  ["20270328", "T023000", "T043000", "2027-03-28T01:30", "2027-03-28T02:30"],
  ["20271031", "T023000", "T043000", "2027-10-31T00:30", "2027-10-31T03:30"],
])(
  "keeps Berlin times across the clock change on %s%s",
  (day, start, end, from, to) => {
    const [first] = days(
      pickup
        .replace("20270321T090000", day + start)
        .replace("20270321T093000", day + end),
    );
    expect(first?.start.toISOString()).toContain(from);
    expect(first?.end.toISOString()).toContain(to);
  },
);

test("offers no move in a zone that the file does not define", () => {
  const movable = (ical: string) => days(ical).some((day) => day.edit);
  // ical.js calls such a zone "floating", which must never be written back.
  const without = pickup.replace(/BEGIN:VTIMEZONE[^]*END:VTIMEZONE\r\n/, "");
  expect(without).toContain("DTSTART;TZID=Europe/Berlin");
  for (const ical of [
    without.replaceAll("Europe/Berlin", "Europe/London"),
    without,
    pickup.replace("DTEND;TZID=Europe/Berlin", "DTEND;TZID=Europe/London"),
  ])
    expect(movable(ical)).toBe(false);
});
