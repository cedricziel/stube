import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { club, Fake, occurrence, own, place } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

let n = 0;
const event = (
  title: string,
  start: string,
  end: string,
  more: Parameters<typeof occurrence>[3] = {},
) => occurrence(title, start, end, { id: `stube:calendar:event:${String(n++)}`, ...more });
const at = (title: string, start: string, end: string) =>
  event(title, `2027-03-17T${start}:00`, `2027-03-17T${end}:00`);

function busy() {
  const fake = new Fake();
  fake.calendars.push(place(club, "added", "Club", "red"));
  fake.days = [
    event("Fair", "2027-03-16", "2027-03-19"),
    event("Dentist", "2027-03-17T08:15:00", "2027-03-17T09:00:00", {
      calendar: own,
      place: "Main Street 1",
    }),
    at("Call", "08:30", "09:30"),
    event("Night train", "2027-03-17T22:00:00", "2027-03-18T02:00:00"),
  ];
  return fake;
}

async function openDay(fake: Fake, locale?: string) {
  const view = fake.open(locale);
  await fireEvent.click(view.getByRole("radio", { name: "Day" }));
  await waitFor(() => {
    expect(view.getAllByRole("listitem").length).toBeGreaterThan(0);
  });
  return view;
}
const labels = (list: HTMLElement) =>
  within(list)
    .getAllByRole("button")
    .map((button) => button.getAttribute("aria-label"));

test("shows one day with all-day events above", async () => {
  const fake = busy();
  const view = await openDay(fake);
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "Wednesday, 17 March 2027",
  );
  // Only this day is asked for.
  const asked = fake.asked.at(-1);
  expect(asked?.get("from")).toBe("2027-03-17");
  expect(asked?.get("to")).toBe("2027-03-18");
  const box = (name: RegExp) =>
    view.getByRole("button", { name }).getBoundingClientRect();
  const [fair, dentist, call] = [/^Fair/, /^Dentist/, /^Call/].map(box);
  expect(fair?.bottom).toBeLessThanOrEqual(dentist?.top ?? 0);
  // Side by side, and not on top of each other.
  expect(dentist?.right).toBeLessThanOrEqual((call?.left ?? 0) + 0.5);
  expect(call?.top).toBeGreaterThan(dentist?.top ?? 0);
  // It opens where the day begins, and the page itself does not scroll sideways.
  const hours = view.getByRole("region", { name: "Hours" });
  expect(hours.scrollTop).toBeGreaterThan(0);
  expect(dentist?.top).toBeGreaterThan(hours.getBoundingClientRect().top);
  expect(dentist?.bottom).toBeLessThan(hours.getBoundingClientRect().bottom);

  // The row above the hours stays in view, however far one scrolls.
  hours.scrollTop = hours.scrollHeight;
  expect(Math.abs(box(/^Fair/).top - (fair?.top ?? 0))).toBeLessThan(1);

  await fireEvent.click(view.getByRole("button", { name: "Next day" }));
  await view.findByRole("button", { name: /^Night train.*from the day before/ });
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "Thursday, 18 March 2027",
  );
  await fireEvent.click(view.getByRole("button", { name: "Previous day" }));
  await view.findByRole("button", { name: /^Dentist/ });
});

test("reads as a list in order of time", async () => {
  const view = await openDay(busy());
  const list = view.getByRole("list", { name: "Wednesday, 17 March 2027" });
  expect(labels(list)).toEqual([
    "Fair, All day · 16 Mar – 18 Mar, Household, continues from the day before, continues on the next day",
    "Dentist, 08:15 – 09:00, Private, Main Street 1",
    "Call, 08:30 – 09:30, Household",
    "Night train, 22:00 – 18 Mar, 02:00, Household, continues on the next day",
  ]);
  for (const scheme of ["light", "dark"]) {
    document.documentElement.dataset["scheme"] = scheme;
    expect(await axeViolations(view.container)).toEqual([]);
  }
  delete document.documentElement.dataset["scheme"];
});

test("opens the rest behind +n", async () => {
  const fake = new Fake();
  fake.days = Array.from({ length: 10 }, (_, n) =>
    at(`Lesson ${String(n)}`, "09:00", "10:00"),
  );
  fake.event = () => Fake.problem(503, "Busy");
  const view = await openDay(fake);
  expect(view.getAllByRole("button", { name: /^Lesson/ })).toHaveLength(3);
  await fireEvent.click(
    view.getByRole("button", { name: "7 more on Wednesday, 17 March 2027" }),
  );
  const dialog = await view.findByRole("dialog", {
    name: "Wednesday, 17 March 2027",
  });
  expect(
    within(dialog).getAllByRole("button", { name: /^Lesson/ }),
  ).toHaveLength(10);
  // An event in the list opens, and the list is gone.
  await fireEvent.click(within(dialog).getByRole("button", { name: "Lesson 8" }));
  await view.findByText(/Could not open “Lesson 8”/);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("says when events are missing", async () => {
  const fake = busy();
  fake.incomplete = true;
  const view = await openDay(fake);
  expect(view.getByRole("status").textContent).toMatch(
    /Some events are missing.*Hiding a calendar can help/s,
  );
  await fireEvent.click(view.getByRole("checkbox", { name: "Household" }));
  expect(view.queryByRole("button", { name: /^Fair/ })).toBeNull();
  expect(view.getByRole("button", { name: /^Dentist/ })).toBeTruthy();
  expect(view.queryByText(/No events/i)).toBeNull();
});

test("opens with the last view", async () => {
  const fake = busy();
  await openDay(fake);
  cleanup();
  const again = fake.open();
  await again.findByRole("region", { name: "Hours" });
  expect(
    (again.getByRole("radio", { name: "Day" }) as HTMLInputElement).checked,
  ).toBe(true);
  cleanup();
  // Somebody else in the same browser starts afresh.
  await busy().open().findByRole("grid");
});

test("an event opens from the hours and gets the focus back", async () => {
  const fake = busy();
  fake.event = () =>
    Response.json({
      etag: '"tag"',
      has_reminder: false,
      event: {
        calendar: own,
        title: "Dentist",
        start: { date_time: "2027-03-17T08:15:00", time_zone: "Europe/Berlin" },
        end: { date_time: "2027-03-17T09:00:00", time_zone: "Europe/Berlin" },
        repeat: null,
        location: null,
        notes: null,
      },
    });
  const view = await openDay(fake);
  await fireEvent.click(view.getByRole("button", { name: /^Dentist/ }));
  await view.findByRole("form");
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("aria-label")).toMatch(
      /^Dentist/,
    );
  });
});

test.each([360, 1100])("Day fits %s pixels", async (width) => {
  await page.viewport(width, 740);
  const view = await openDay(busy());
  const section = view.getByRole("region", { name: "Calendar" });
  expect(section.scrollWidth).toBeLessThanOrEqual(section.clientWidth);
  const hours = view.getByRole("region", { name: "Hours" });
  expect(hours.scrollWidth).toBeLessThanOrEqual(hours.clientWidth);
  for (const button of within(hours).getAllByRole("button"))
    expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(22);
});
