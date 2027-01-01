import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { Fake, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

function busy() {
  const fake = new Fake();
  fake.days = [
    occurrence("Dentist", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:a",
    }),
    occurrence("Concert", "2027-03-19T19:00:00", "2027-03-19T21:00:00", {
      id: "stube:calendar:event:b",
    }),
  ];
  return fake;
}

/** Opens with the view that this browser kept. */
async function open(last: "day" | "work" | "week", width = 360) {
  await page.viewport(width, 740);
  const fake = busy();
  fake.last = last;
  const view = fake.open();
  await view.findByRole("radio", { name: "Month" });
  return { fake, view };
}
const list = (view: ReturnType<Fake["open"]>) =>
  view.container.querySelector<HTMLElement>("[data-list]") ?? view.container;
const kept = (fake: Fake) =>
  localStorage.getItem(
    `stube.calendar.view.${fake.ctx.session.householdId}.${fake.accountId}`,
  );

test("Day on a phone lists the day below the hours", async () => {
  const { view } = await open("day");
  await view.findByRole("heading", { level: 3, name: /17 March 2027/ });
  await waitFor(() => {
    expect(
      within(list(view)).getByRole("button", { name: /^Dentist/ }),
    ).toBeTruthy();
  });
  view.getByRole("region", { name: "Hours" });
  expect(await axeViolations(view.container)).toEqual([]);
});

test("Week on a phone is a strip of seven days and the list of one", async () => {
  const { view } = await open("week");
  const strip = await view.findByRole("grid");
  expect(within(strip).getAllByRole("gridcell")).toHaveLength(7);
  expect(view.queryByRole("region", { name: "Hours" })).toBeNull();
  const friday = await within(strip).findByRole("button", {
    name: /19 March.*1 event/,
  });
  await fireEvent.click(friday);
  await view.findByRole("heading", { level: 3, name: /19 March 2027/ });
  await view.findByRole("button", { name: /Concert/ });
  expect(view.queryByRole("button", { name: /Dentist/ })).toBeNull();
  expect(await axeViolations(view.container)).toEqual([]);
});

test("the keyboard moves through the strip and past its week", async () => {
  const { view } = await open("week");
  const strip = await view.findByRole("grid");
  const focused = () =>
    (document.activeElement as HTMLElement).closest("td")?.dataset["day"];
  within(strip)
    .getByRole("button", { name: /17 March/ })
    .focus();
  await fireEvent.keyDown(strip, { key: "ArrowRight" });
  await waitFor(() => {
    expect(focused()).toBe("2027-03-18");
  });
  await fireEvent.keyDown(strip, { key: "PageDown" });
  await waitFor(() => {
    expect(focused()).toBe("2027-03-25");
  });
  // Up and down are left to the page.
  expect(await fireEvent.keyDown(strip, { key: "ArrowDown" })).toBe(true);
});

test("a phone shows a kept work week as the week and keeps it for a wide window", async () => {
  const { fake, view } = await open("work");
  expect(view.queryByRole("radio", { name: "Work week" })).toBeNull();
  expect(
    (view.getByRole("radio", { name: "Week" }) as HTMLInputElement).checked,
  ).toBe(true);
  expect(
    within(await view.findByRole("grid")).getAllByRole("gridcell"),
  ).toHaveLength(7);
  await waitFor(() => {
    expect(fake.asked.at(-1)?.get("to")).toBe("2027-03-22");
  });
  expect(kept(fake)).toBe("work");

  await page.viewport(1100, 740);
  await waitFor(() => {
    expect(
      (view.getByRole("radio", { name: "Work week" }) as HTMLInputElement)
        .checked,
    ).toBe(true);
  });
  await waitFor(() => {
    expect(fake.asked.at(-1)?.get("to")).toBe("2027-03-20");
  });
});

test.each([360, 1100])(
  "Import and Refresh are in the menu at %s pixels",
  async (width) => {
    const { view } = await open("week", width);
    const more = await view.findByRole("button", { name: "More actions" });
    expect(view.queryByRole("button", { name: "Import" })).toBeNull();
    expect(view.queryByRole("button", { name: "Refresh" })).toBeNull();
    more.focus();
    await fireEvent.keyDown(more, { key: "ArrowDown" });
    const names = (await view.findAllByRole("menuitem")).map((item) =>
      item.textContent.trim(),
    );
    expect(names.slice(0, 2)).toEqual(["Import", "Refresh"]);
  },
);
