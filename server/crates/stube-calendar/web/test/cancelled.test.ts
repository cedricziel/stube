import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { Fake, occurrence } from "./fake.ts";
import { loadTexts } from "../src/texts/index.ts";

beforeEach(async () => {
  await page.viewport(360, 740);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const trip = "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20";
const sports = "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21";
const dentist = "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b22";

function household(last = "month") {
  const fake = new Fake();
  fake.last = last;
  fake.days = [
    occurrence("School trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: trip,
      cancelled: true,
    }),
    occurrence("Sports day", "2027-03-20", "2027-03-21", {
      id: sports,
      cancelled: true,
    }),
    occurrence("Dentist", "2027-03-21T13:00:00", "2027-03-21T14:00:00", {
      id: dentist,
    }),
  ];
  return fake;
}

const lineThrough = (element: Element) =>
  getComputedStyle(element).textDecorationLine.split(/\s+/).includes("line-through");

const colourOf = (root: HTMLElement, variable: string) => {
  const probe = document.createElement("span");
  probe.style.color = `var(${variable})`;
  root.append(probe);
  const colour = getComputedStyle(probe).color;
  probe.remove();
  return colour;
};

function found<T>(value: T | null | undefined, what: string): T {
  if (value == null) throw new Error(`Missing ${what}`);
  return value;
}

function expectDayList(view: ReturnType<Fake["open"]>, title: string, word: string) {
  const list = found(view.container.querySelector("ol"), "day list");
  expect(list, "day list").toBeTruthy();
  const row = found(
    [...list.querySelectorAll("li")].find((item) =>
      item.textContent.includes(title),
    ),
    "day list row",
  );
  expect(row, "day list row").toBeTruthy();
  const button = found(
    row.querySelector<HTMLButtonElement>("button[data-event]"),
    "day list button",
  );
  expect(button, "day list button").toBeTruthy();
  expect(button.textContent.trim()).toBe(title);
  expect(button.getAttribute("aria-label") ?? button.textContent).toMatch(
    new RegExp(word, "i"),
  );
  expect(lineThrough(button), "day list title crossed out").toBe(true);
  const mark = found(
    row.querySelector<HTMLElement>(".cancelled-mark"),
    "cancelled mark",
  );
  expect(mark.textContent.trim()).toBe(word);
  expect(mark.checkVisibility(), "day list word visible").toBe(true);
  expect(getComputedStyle(mark).color, "cancelled mark uses danger").toBe(
    colourOf(row, "--danger"),
  );
}

function expectHoursBlock(hours: HTMLElement, title: string, word: string) {
  const block = found(
    [...hours.querySelectorAll<HTMLElement>(".block button[data-event]")].find(
      (button) => button.textContent.includes(title),
    ),
    "hours block",
  );
  expect(block, "hours block").toBeTruthy();
  const strike = found(
    block.querySelector<HTMLElement>(".strike"),
    "block title",
  );
  expect(strike.textContent.trim()).toBe(title);
  expect(lineThrough(strike), "hours title crossed out").toBe(true);
  const mark = found(
    block.querySelector<HTMLElement>(".cancelled-word"),
    "block cancelled word",
  );
  expect(mark.textContent.trim()).toBe(word);
  expect(mark.checkVisibility(), "hours word visible").toBe(true);
  expect(mark.getBoundingClientRect().width).toBeGreaterThan(0);
  expect(block.getAttribute("aria-label") ?? "").toMatch(new RegExp(word, "i"));
}

function expectHoursBar(hours: HTMLElement, title: string, word: string) {
  const bar = found(
    [...hours.querySelectorAll<HTMLElement>(".bar button[data-event]")].find(
      (button) => button.textContent.includes(title),
    ),
    "all-day bar",
  );
  expect(bar, "all-day bar").toBeTruthy();
  const strike = found(
    bar.querySelector<HTMLElement>(".strike"),
    "bar title",
  );
  expect(strike.textContent.trim()).toBe(title);
  expect(lineThrough(strike), "bar title crossed out").toBe(true);
  const mark = found(
    bar.querySelector<HTMLElement>(".cancelled-word"),
    "bar cancelled word",
  );
  expect(mark.textContent.trim()).toBe(word);
  expect(mark.checkVisibility(), "bar word visible").toBe(true);
  expect(bar.getAttribute("aria-label") ?? "").toMatch(new RegExp(word, "i"));
}

function expectMonthTitle(view: ReturnType<Fake["open"]>, title: string, word: string) {
  const grid = view.getByRole("grid");
  const cell = found(
    grid.querySelector<HTMLElement>('td[data-day="2027-03-17"]'),
    "month cell",
  );
  expect(cell, "month cell").toBeTruthy();
  const name = found(
    cell.querySelector<HTMLElement>(".titles .title .name"),
    "month title",
  );
  expect(name.textContent.trim()).toBe(title);
  expect(lineThrough(name), "month title crossed out").toBe(true);
  expect(cell.querySelector(".titles")?.textContent).toContain(word);
}

const as = (view: ReturnType<Fake["open"]>, name: string) =>
  fireEvent.click(view.getByRole("radio", { name }));

test("says that an event is cancelled", async () => {
  for (const viewName of ["Month", "Week", "Day"] as const) {
    await page.viewport(360, 740);
    const view = household(viewName.toLowerCase()).open();
    if (viewName !== "Month") await as(view, viewName);
    await view.findAllByText("School trip");
    await waitFor(() => {
      expect(view.container.querySelector("ol li [data-event]")).toBeTruthy();
    });
    expectDayList(view, "School trip", "Cancelled");
    if (viewName === "Day") {
      expectHoursBlock(
        found(
        view.container.querySelector<HTMLElement>(".hours"),
        "hours",
      ),
        "School trip",
        "Cancelled",
      );
      expect(view.container.querySelector("[data-list]")).toBeTruthy();
    } else {
      const cell = found(
        view.container.querySelector<HTMLElement>(
          'td[data-day="2027-03-17"]',
        ),
        "month cell",
      );
      expect(cell.querySelector(".many")?.textContent.trim()).toBe("1");
    }
    expect(await axeViolations(view.container)).toEqual([]);
    cleanup();
  }
});

test("shows a cancelled event crossed out in the month", async () => {
  await page.viewport(1100, 860);
  const view = household("month").open();
  await view.findAllByText("School trip");
  expectMonthTitle(view, "School trip", "Cancelled");
  expectDayList(view, "School trip", "Cancelled");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("shows cancelled events crossed out in hours and all-day bars", async () => {
  await page.viewport(1100, 740);
  const view = household("week").open();
  const hours = await view.findByRole("region", { name: "Hours" });
  await waitFor(() => {
    expect(hours.querySelector(".block button[data-event]")).toBeTruthy();
    expect(hours.querySelector(".bar button[data-event]")).toBeTruthy();
  });
  expectHoursBlock(hours, "School trip", "Cancelled");
  expectHoursBar(hours, "Sports day", "Cancelled");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("keeps a cancelled all-day bar visible at 360 pixels with a long title", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  fake.last = "day";
  fake.days = [
    occurrence(
      "A very long school trip title that keeps going and going all day",
      "2027-03-17",
      "2027-03-18",
      { id: sports, cancelled: true },
    ),
  ];
  const view = fake.open();
  const hours = await view.findByRole("region", { name: "Hours" });
  await waitFor(() => {
    expect(hours.querySelector(".bar button[data-event]")).toBeTruthy();
  });
  const bar = found(
    hours.querySelector<HTMLElement>(".bar button[data-event]"),
    "all-day bar",
  );
  const mark = found(
    bar.querySelector<HTMLElement>(".cancelled-word"),
    "bar cancelled word",
  );
  const strike = found(
    bar.querySelector<HTMLElement>(".strike"),
    "bar title",
  );
  const bounds = bar.getBoundingClientRect();
  const word = mark.getBoundingClientRect();
  expect(lineThrough(strike), "bar title crossed out").toBe(true);
  expect(mark.textContent.trim()).toBe("Cancelled");
  expect(word.width, "cancelled word visible").toBeGreaterThan(0);
  expect(word.left).toBeGreaterThanOrEqual(bounds.left);
  expect(word.right, "cancelled word inside the bar").toBeLessThanOrEqual(
    bounds.right + 1,
  );
  expect(strike.scrollWidth).toBeGreaterThan(strike.clientWidth);
  expect(await axeViolations(view.container)).toEqual([]);
});

test.each([
  [600, "en-GB", "Cancelled"],
  [900, "en-GB", "Cancelled"],
  [600, "de-DE", "Abgesagt"],
  [900, "de-DE", "Abgesagt"],
])(
  "keeps a cancelled one-day bar readable in the week at %i pixels in %s",
  async (width, locale, word) => {
    await page.viewport(width, 740);
    await loadTexts(locale);
    const fake = new Fake();
    fake.last = "week";
    fake.days = [
      occurrence("School trip", "2027-03-17", "2027-03-18", {
        id: sports,
        cancelled: true,
      }),
    ];
    const view = fake.open(locale);
    const hours = found(
      view.container.querySelector<HTMLElement>(".hours"),
      "hours",
    );
    await waitFor(() => {
      expect(hours.querySelector(".bar button[data-event]")).toBeTruthy();
    });
    const bar = found(
      hours.querySelector<HTMLElement>(".bar button[data-event]"),
      "all-day bar",
    );
    const strike = found(
      bar.querySelector<HTMLElement>(".strike"),
      "bar title",
    );
    const mark = found(
      bar.querySelector<HTMLElement>(".cancelled-word"),
      "cancelled word",
    );
    expect(lineThrough(strike), "bar title crossed out").toBe(true);
    expect(strike.textContent.trim()).toBe("School trip");
    expect(mark.textContent.trim()).toBe(word);
    expect(bar.getAttribute("aria-label") ?? "").toMatch(new RegExp(word, "i"));
    expect(strike.getBoundingClientRect().width, "title width").toBeGreaterThanOrEqual(10);
    expect(mark.getBoundingClientRect().width, "label width").toBeGreaterThan(0);
  },
);

test.each([
  ["de", "Abgesagt"],
  ["de-x-formal", "Abgesagt"],
])("says that an event is cancelled in %s", async (locale, word) => {
  await loadTexts(locale);
  const view = household("day").open(locale);
  await view.findAllByText("School trip");
  await waitFor(() => {
    expect(view.container.querySelector("ol li [data-event]")).toBeTruthy();
  });
  expectDayList(view, "School trip", word);
  expectHoursBlock(
    found(
        view.container.querySelector<HTMLElement>(".hours"),
        "hours",
      ),
    "School trip",
    word,
  );
  expect(await axeViolations(view.container)).toEqual([]);
});
