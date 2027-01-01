import { expect, test } from "vitest";
import { bars, blocks } from "../src/layout.ts";
import { byDay, shortRange, timeWords, type Occurrence } from "../src/month.ts";

/** An event as the server answers it for Berlin. */
const event = (
  title: string,
  start: string,
  end: string,
  more: Partial<Occurrence> = {},
): Occurrence => ({
  id: "stube:calendar:event:" + title,
  calendar: "stube:calendar:calendar:1",
  etag: '"tag"',
  title,
  place: null,
  start,
  end,
  all_day: start.length === 10,
  repeats: false,
  first: false,
  changed: false,
  recurrence_id: null,
  too_often: false,
  ...more,
});
/** The same day, by the clock, in winter time. */
const at = (title: string, start: string, end: string) =>
  event(title, `2027-03-18T${start}:00+01:00`, `2027-03-18T${end}:00+01:00`);
const lanes = (found: ReturnType<typeof blocks>) =>
  found.blocks.map(({ event, lane, lanes }) => [event.title, lane, lanes]);

test("puts overlapping events in lanes", () => {
  const three = [
    at("Long", "09:00", "12:00"),
    at("Short", "09:30", "10:00"),
    at("Third", "09:45", "11:00"),
    // It overlaps nothing of the chain and has the full width.
    at("Later", "12:00", "13:00"),
  ];
  expect(lanes(blocks(three, "2027-03-18", 4))).toEqual([
    ["Long", 0, 3],
    ["Short", 1, 3],
    ["Third", 2, 3],
    ["Later", 0, 1],
  ]);
  // A lane is used again after its event ends, also in a chain.
  const chain = [
    at("Long", "09:00", "12:00"),
    at("One", "09:00", "10:00"),
    at("Two", "10:00", "11:00"),
  ];
  expect(lanes(blocks(chain, "2027-03-18", 4))).toEqual([
    ["Long", 0, 2],
    ["One", 1, 2],
    ["Two", 1, 2],
  ]);
  // Short events do not cover each other: each needs a line of text.
  const short = [at("A", "09:00", "09:05"), at("B", "09:10", "09:15")];
  expect(lanes(blocks(short, "2027-03-18", 4))).toEqual([
    ["A", 0, 2],
    ["B", 1, 2],
  ]);
});

test("counts what does not fit", () => {
  const ten = Array.from({ length: 10 }, (_, n) =>
    at(String(n), "09:00", "10:00"),
  );
  const found = blocks([...ten, at("Free", "11:00", "12:00")], "2027-03-18", 3);
  expect(lanes(found)).toEqual([
    ["0", 0, 3],
    ["1", 1, 3],
    ["Free", 0, 1],
  ]);
  expect(found.more).toEqual([
    { top: 540, height: 60, lane: 2, lanes: 3, held: ten.slice(2) },
  ]);
});

test("splits an event at midnight", () => {
  const night = event(
    "Night train",
    "2027-03-18T22:00:00+01:00",
    "2027-03-19T02:00:00+01:00",
  );
  expect(blocks([night], "2027-03-18", 4).blocks).toEqual([
    {
      event: night,
      top: 1320,
      height: 120,
      lane: 0,
      lanes: 1,
      before: false,
      after: true,
    },
  ]);
  expect(blocks([night], "2027-03-19", 4).blocks).toEqual([
    {
      event: night,
      top: 0,
      height: 120,
      lane: 0,
      lanes: 1,
      before: true,
      after: false,
    },
  ]);
  // One that ends at midnight goes on nowhere, and a late one stays inside the day.
  const evening = event(
    "Party",
    "2027-03-18T20:00:00+01:00",
    "2027-03-19T00:00:00+01:00",
  );
  const late = at("Late", "23:50", "23:55");
  const [party, last] = blocks([evening, late], "2027-03-18", 4).blocks;
  expect(party).toMatchObject({ top: 1200, height: 240, after: false });
  expect(last).toMatchObject({ top: 1410, height: 30 });
});

test("moves 24 hours and more above the hours", () => {
  const days = ["2027-03-18", "2027-03-19", "2027-03-20"];
  const found = [
    event("Fair", "2027-03-17", "2027-03-20"),
    event("Hike", "2027-03-18T08:00:00+01:00", "2027-03-19T14:00:00+01:00"),
    event("Day", "2027-03-20", "2027-03-21"),
    at("Lunch", "12:00", "13:00"),
  ];
  const events = byDay(found, "2027-03-18", "2027-03-21");
  expect(
    blocks(events.get("2027-03-18") ?? [], "2027-03-18", 4).blocks.map(
      ({ event }) => event.title,
    ),
  ).toEqual(["Lunch"]);
  const row = bars(events, days, 3);
  expect(row.lines).toBe(2);
  const words = row.days.map(({ bars }) =>
    bars.map(({ event, line, span, before, after }) => [
      event.title,
      line,
      span,
      before,
      after,
    ]),
  );
  expect(words).toEqual([
    [
      ["Fair", 0, 2, true, true],
      ["Hike", 1, 2, false, true],
    ],
    // The title stands in the first day only.
    [
      ["Fair", 0, 0, true, false],
      ["Hike", 1, 0, true, false],
    ],
    [["Day", 0, 1, false, false]],
  ]);
});

test("shows three lines above the hours and counts the rest", () => {
  const days = ["2027-03-18", "2027-03-19"];
  const five = Array.from({ length: 5 }, (_, n) =>
    event(String(n), "2027-03-18", n === 4 ? "2027-03-20" : "2027-03-19"),
  );
  const row = bars(byDay(five, "2027-03-18", "2027-03-20"), days, 3);
  // The longest comes first, so that it lies above its days without a gap.
  expect(row.days[0]?.bars.map(({ event }) => event.title)).toEqual([
    "4",
    "0",
    "1",
  ]);
  expect(row.days.map(({ more }) => more)).toEqual([2, 0]);
  expect(row.lines).toBe(4);
});

test("an event that repeats too often is above the hours", () => {
  const pulse = event("Pulse", "1970-01-01T00:00:00+01:00", "9999", {
    too_often: true,
  });
  const row = bars(new Map([["2027-03-18", [pulse]]]), ["2027-03-18"], 3);
  expect(row.days[0]?.bars[0]).toMatchObject({ before: false, after: false });
  expect(blocks([pulse], "2027-03-18", 4).blocks).toEqual([]);
});

test("places both hours of the autumn change", () => {
  const day = "2027-10-31";
  const first = event(
    "First",
    `${day}T02:30:00+02:00`,
    `${day}T02:45:00+02:00`,
  );
  const second = event(
    "Second",
    `${day}T02:30:00+01:00`,
    `${day}T02:45:00+01:00`,
  );
  // By the clock it ends before it starts.
  const across = event(
    "Across",
    `${day}T02:50:00+02:00`,
    `${day}T02:10:00+01:00`,
  );
  const found = blocks([first, second], day, 4).blocks;
  expect(found.map(({ event, top, lane }) => [event.title, top, lane])).toEqual(
    [
      ["First", 150, 0],
      ["Second", 150, 1],
    ],
  );
  expect(blocks([across], day, 4).blocks[0]).toMatchObject({
    top: 170,
    height: 30,
  });
  const words = timeWords("en-GB", "Europe/Berlin");
  expect(words(first, day)).toBe("02:30 (UTC+02:00) – 02:45 (UTC+02:00)");
  expect(words(second, day)).toBe("02:30 (UTC+01:00) – 02:45 (UTC+01:00)");
  // Any other time is clear without it.
  expect(
    words(event("Tea", `${day}T04:00:00+01:00`, `${day}T05:00:00+01:00`), day),
  ).toBe("04:00 – 05:00");
});

test("leaves the missing hour of spring empty", () => {
  const day = "2027-03-28";
  const found = blocks(
    [
      event("Before", `${day}T01:00:00+01:00`, `${day}T03:00:00+02:00`),
      event("After", `${day}T03:00:00+02:00`, `${day}T04:00:00+02:00`),
    ],
    day,
    4,
  ).blocks;
  expect(found.map(({ top, height, lanes }) => [top, height, lanes])).toEqual([
    [60, 120, 1],
    [180, 60, 1],
  ]);
  // From midnight to midnight is a whole day by the clock, also when it had 23 hours.
  const whole = event(
    "Whole",
    `${day}T00:00:00+01:00`,
    "2027-03-29T00:00:00+02:00",
  );
  expect(bars(new Map([[day, [whole]]]), [day], 3).lines).toBe(1);
});

test("a short title names the year only when it is another one", () => {
  const today = "2026-12-29";
  const range = (from: string, to: string) =>
    shortRange("en-GB", today)(from, to).replaceAll(/\s/g, " ");
  expect(range(today, today)).toBe("Tue 29 Dec");
  expect(range("2026-12-28", "2027-01-03")).toBe("28 Dec – 3 Jan");
  expect(range("2026-12-14", "2026-12-20")).toMatch(/^14 ?– ?20 Dec$/);
  expect(range("2027-01-04", "2027-01-10")).toMatch(/^4 ?– ?10 Jan 2027$/);
  expect(range("2027-01-04", "2027-01-04")).toMatch(/^Mon,? 4 Jan 2027$/);
});
