import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { addMonths, byDay, weekend, weeks, weekStart } from "../src/month.ts";
import { Fake, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

function household() {
  const fake = new Fake();
  fake.days = [
    occurrence("Zahnärztin", "2027-03-17T14:30:00", "2027-03-17T15:15:00", {
      place: "Hauptstraße 1",
    }),
    occurrence("Easter", "2027-03-26", "2027-03-30"),
    occurrence("Choir", "2027-04-09T19:30:00", "2027-04-09T21:30:00", {
      repeats: true,
    }),
  ];
  return fake;
}

test("marks today and lists its events", async () => {
  const view = household().open();
  await view.findByText("Zahnärztin", { selector: "button" });
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "March 2027",
  );
  const today = view.getByRole("button", { current: "date" });
  expect(today.getAttribute("aria-label")).toBe(
    "Wednesday, 17 March 2027, today, 1 event",
  );
  expect(today.closest("td")?.getAttribute("aria-selected")).toBe("true");
  expect(view.getByText("14:30 – 15:15")).toBeTruthy();
  expect(view.getByText("Hauptstraße 1")).toBeTruthy();

  // An event of several days is on each of them, and says how long it is.
  for (const day of ["26", "27", "28", "29"])
    expect(
      view.getByRole("button", { name: new RegExp(`${day} March.*1 event$`) }),
    ).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: /30 March/ }));
  expect(view.getByText("No events on this day")).toBeTruthy();
  await fireEvent.click(view.getByRole("button", { name: /28 March/ }));
  expect(view.getByText("All day · 26 Mar – 29 Mar")).toBeTruthy();
});

test("moves by month and back to Today", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByText("Zahnärztin", { selector: "button" });
  expect(fake.asked[0]?.get("from")).toBe("2027-03-01");
  expect(fake.asked[0]?.get("to")).toBe("2027-04-05");
  await fireEvent.click(view.getByRole("button", { name: "Next month" }));
  await view.findByRole("button", { name: "Friday, 9 April 2027, 1 event" });
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "April 2027",
  );
  expect(view.queryByText("Zahnärztin")).toBeNull();
  await fireEvent.click(view.getByRole("button", { name: "Previous month" }));
  await fireEvent.click(view.getByRole("button", { name: "Previous month" }));
  await view.findByRole("button", { name: /17 February 2027, no events/ });
  await fireEvent.click(view.getByRole("button", { name: "Today" }));
  await view.findByText("Zahnärztin", { selector: "button" });
});

test("reads every page of a busy month", async () => {
  const fake = household();
  fake.pageSize = 2;
  fake.days = Array.from({ length: 5 }, (_, n) =>
    occurrence(`Lesson ${String(n)}`, "2027-03-17", "2027-03-18"),
  );
  const view = fake.open();
  await view.findByText("Lesson 4", { selector: "button" });
  expect(fake.asked).toHaveLength(3);
  expect(
    view.getByRole("button", { name: /17 March.*today, 5 events/ }),
  ).toBeTruthy();
});

test("clears the month on denial", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByText("Zahnärztin", { selector: "button" });
  fake.denied = 403;
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await view.findByText("Access revoked");
  expect(view.queryByText("Zahnärztin")).toBeNull();
  expect(view.queryByRole("grid")).toBeNull();
  expect(view.queryByRole("button", { name: "New event" })).toBeNull();
  fake.denied = 0;
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await view.findByText("Zahnärztin", { selector: "button" });
});

test("says when events are missing or repeat too often", async () => {
  const fake = household();
  fake.incomplete = true;
  fake.days = [
    occurrence("Pulse", "1970-01-01T00:00:00", "1970-01-01T00:00:00", {
      repeats: true,
      too_often: true,
      end: "9999",
    }),
  ];
  const view = fake.open();
  expect((await view.findByRole("status")).textContent).toContain(
    "Some events are missing",
  );
  // Neither a number nor an empty day is a fact now.
  await fireEvent.click(
    view.getByRole("button", { name: /1 March.*, at least 1 event$/ }),
  );
  expect(view.getByText("Repeats too often to show")).toBeTruthy();
  expect(view.getAllByRole("button", { name: /at least 1/ })).toHaveLength(1);
  await fireEvent.click(
    view.getByRole("button", { name: /, 2 March.*, events may be missing$/ }),
  );
  expect(view.getByText("Events of this day may be missing")).toBeTruthy();
  expect(view.queryByText(/No events/i)).toBeNull();
});

test("arrow keys move between days", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByText("Zahnärztin", { selector: "button" });
  const focused = () => document.activeElement?.getAttribute("aria-label");
  view.getByRole("button", { current: "date" }).focus();
  for (const [key, day] of [
    ["{ArrowRight}", "Thursday, 18 March"],
    ["{ArrowDown}", "Thursday, 25 March"],
    ["{ArrowLeft}", "Wednesday, 24 March"],
    ["{Home}", "Monday, 22 March"],
    ["{End}", "Sunday, 28 March"],
    ["{ArrowUp}", "Sunday, 21 March"],
    ["{PageDown}", "Wednesday, 21 April"],
    ["{PageUp}", "Sunday, 21 March"],
  ] as const) {
    await userEvent.keyboard(key);
    await waitFor(() => {
      expect(focused()).toContain(day);
    });
  }
  // One stop for the whole month.
  expect(view.container.querySelectorAll('td [tabindex="0"]')).toHaveLength(1);
  await userEvent.keyboard("{ArrowDown}{ArrowDown}");
  await view.findByRole("button", { name: /9 April 2027, 1 event/ });
  expect(focused()).toContain("Sunday, 4 April");
});

test.each([360, 1100])("fits %s pixels", async (width) => {
  await page.viewport(width, 740);
  const fake = household();
  fake.days.push(
    ...Array.from({ length: 4 }, (_, n) =>
      occurrence("A".repeat(200) + String(n), "2027-03-18", "2027-03-19", {
        place: "B".repeat(200),
      }),
    ),
  );
  const view = fake.open();
  await view.findByText("Zahnärztin", { selector: "button" });
  await fireEvent.click(view.getByRole("button", { name: /18 March.*4 ev/ }));
  const section = view.container.querySelector("section");
  expect(section?.scrollWidth).toBe(section?.clientWidth);
  for (const day of view.container.querySelectorAll("td")) {
    const { width, height } = day.getBoundingClientRect();
    expect(Math.min(width, height)).toBeGreaterThanOrEqual(44);
  }
  expect(await axeViolations(view.container)).toEqual([]);
});

test("uses the names and the week of the person's language", async () => {
  const german = household().open("de-DE");
  await german.findByText("März 2027");
  const heads = (view: typeof german) =>
    view.getAllByRole("columnheader").map((head) => head.textContent);
  expect(heads(german)[0]).toBe("Mo");
  cleanup();
  const american = household().open("en-US");
  await american.findByText("2:30 PM – 3:15 PM");
  expect(heads(american)[0]).toBe("Sun");
});

test("starts the week where the browser has no week data", () => {
  const proto = Intl.Locale.prototype as { getWeekInfo?: unknown };
  const original = Object.getOwnPropertyDescriptor(proto, "getWeekInfo");
  const older = Object.getOwnPropertyDescriptor(proto, "weekInfo");
  for (const pass of ["with", "without"]) {
    if (pass === "without") {
      Reflect.deleteProperty(proto, "getWeekInfo");
      Reflect.deleteProperty(proto, "weekInfo");
    }
    expect(["de", "en-US", "ar-EG", "en-GB", "pt-BR"].map(weekStart)).toEqual([
      1, 0, 6, 1, 0,
    ]);
    expect(["de", "en-US", "ar-EG", "he-IL"].map(weekend)).toEqual([
      [6, 0],
      [6, 0],
      [5, 6],
      [5, 6],
    ]);
  }
  if (original) Object.defineProperty(proto, "getWeekInfo", original);
  if (older) Object.defineProperty(proto, "weekInfo", older);
});

test("covers each month with whole weeks", () => {
  expect(weeks("2027-02-10", 1)).toHaveLength(4);
  expect(weeks("2027-05-31", 1)).toHaveLength(6);
  expect(weeks("2027-05-31", 1)[0]?.[0]).toBe("2027-04-26");
  expect(weeks("2027-03-01", 0)[0]?.[0]).toBe("2027-02-28");
  expect(addMonths("2027-01-31", 1)).toBe("2027-02-28");
  expect(addMonths("2027-01-15", -1)).toBe("2026-12-15");
  const late = occurrence("Late", "2027-03-01T22:00:00", "2027-03-02T00:00:00");
  expect([...byDay([late], "2027-03-01", "2027-04-01").keys()]).toEqual([
    "2027-03-01",
  ]);
});
