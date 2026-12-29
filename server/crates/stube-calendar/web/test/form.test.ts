import { expect, test } from "vitest";
import {
  changesOf,
  check,
  dayAt,
  draftOf,
  emptyDraft,
  fieldsOf,
  inWords,
  movedTo,
  type Fields,
} from "../src/form.ts";

const zone = "Europe/Berlin";
const holiday: Fields = {
  calendar: "",
  title: "Holiday",
  start: { date: "2027-03-17" },
  end: { date: "2027-03-17" },
  repeat: null,
  location: null,
  notes: null,
};

test("a new event takes one hour, also over midnight", () => {
  const late = emptyDraft("2027-03-31", zone, "23:30");

  expect([late.startDay, late.startTime]).toEqual(["2027-03-31", "23:30"]);
  expect([late.endDay, late.endTime]).toEqual(["2027-04-01", "00:30"]);
});

test("nothing that is typed halfway makes the form throw", () => {
  const draft = { ...emptyDraft("2027-03-17", zone), allDay: true };
  for (const day of ["", "20271-03-17", "275760-09-13", "2027-02-30"])
    for (const time of ["", "09:00", "9"]) {
      const broken = { ...draft, endDay: day, endTime: time };
      const moved = movedTo(broken, "2027-04-10", "09:00");
      expect(moved.startDay).toBe("2027-04-10");
      expect(movedTo(draft, day, time).startDay).toBe(day);
      for (const allDay of [true, false]) {
        const typed = { ...broken, allDay, startDay: day, until: day };
        expect(fieldsOf(typed)).toBeTruthy();
        expect(inWords(draft, typed, "en")).toBeTruthy();
        expect(check(typed).end).toBeTruthy();
      }
    }
});

test("an event that was stored in an odd way can still get a new title", () => {
  const before = draftOf(holiday, zone);
  expect(before.endDay).toBe("2027-03-17");
  const odd = {
    ...before,
    endDay: "2027-03-01",
    repeat: "daily" as const,
    ends: "count" as const,
    count: "20000",
  };
  const after = { ...odd, title: "Trip" };
  expect(check(after, odd)).toEqual({});
  expect(changesOf(odd, after)).toEqual({ title: "Trip" });
  expect(check({ ...after, startDay: "2027-03-18" }, odd).end).toBeTruthy();
});

test("the day of an event is the one on this device", () => {
  const late = {
    ...emptyDraft("2027-03-17", "America/Los_Angeles"),
    startTime: "22:00",
  };
  expect(dayAt(late, "UTC")).toBe("2027-03-18");
  expect(dayAt(late, "America/Los_Angeles")).toBe("2027-03-17");
  expect(dayAt({ ...late, allDay: true }, "UTC")).toBe("2027-03-17");
  expect(dayAt({ ...late, zone: undefined }, "UTC")).toBe("2027-03-17");
});

test("says what was typed the way a person would", () => {
  const before = emptyDraft("2027-03-17", zone);
  const words = (more: object) =>
    Object.fromEntries(inWords(before, { ...before, ...more }, "en-GB"));
  expect(words({ repeat: "weekly" })).toEqual({
    Repeats: "Every week, on Wednesday",
  });
  expect(words({ repeat: "monthly", interval: "2" })).toEqual({
    Repeats: "Every 2 months",
  });
  expect(
    words({ zone: "America/New_York", endZone: "America/New_York" }),
  ).toMatchObject({ "Time zone": "America/New York" });
});
