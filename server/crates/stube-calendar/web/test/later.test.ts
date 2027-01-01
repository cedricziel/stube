import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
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

let n = 0;
const event = (title: string, day: string, start: string, end: string) =>
  occurrence(title, `2027-03-${day}T${start}:00`, `2027-03-${day}T${end}:00`, {
    id: `stube:calendar:event:${String(n++)}`,
  });

async function openDay(days: ReturnType<typeof event>[]) {
  const fake = new Fake();
  fake.days = days;
  const view = fake.open();
  await fireEvent.click(view.getByRole("radio", { name: "Day" }));
  const hours = await view.findByRole("region", { name: "Hours" });
  return { view, hours };
}

/** Whether the event is between the top and the bottom of the hours. */
function inView(hours: HTMLElement, name: RegExp) {
  const button = hours.querySelector<HTMLElement>(
    `[aria-label^="${name.source.slice(1)}"]`,
  );
  const box = button?.getBoundingClientRect();
  const frame = hours.getBoundingClientRect();
  return !!box && box.top >= frame.top && box.bottom <= frame.bottom;
}

test("a day without today opens about an hour before its first event", async () => {
  const { view, hours } = await openDay([
    event("Concert", "18", "15:00", "16:00"),
  ]);
  await fireEvent.click(view.getByRole("button", { name: "Next day" }));
  await waitFor(() => {
    expect(inView(hours, /^Concert/)).toBe(true);
  });
  const hour = (hours.querySelector(".day")?.clientHeight ?? 0) / 24;
  expect(Math.round(hours.scrollTop / hour)).toBe(14);
});

test("a day without events stays at the morning", async () => {
  const { view, hours } = await openDay([
    event("Concert", "17", "19:00", "20:00"),
  ]);
  await fireEvent.click(view.getByRole("button", { name: "Next day" }));
  await view.findByRole("heading", { name: "Thu 18 Mar" });
  const hour = () => (hours.querySelector(".day")?.clientHeight ?? 0) / 24;
  await waitFor(() => {
    expect(hours.scrollTop / hour()).toBeCloseTo(6.75, 1);
  });
  expect(
    view.queryByRole("button", { name: /more events? (later|earlier)/ }),
  ).toBeNull();
});

test("says that an event is later and scrolls to it", async () => {
  const { view, hours } = await openDay([
    event("Dinner", "17", "20:00", "21:00"),
  ]);
  const later = await view.findByRole("button", { name: "1 more event later" });
  expect(inView(hours, /^Dinner/)).toBe(false);
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(later);
  await waitFor(() => {
    expect(inView(hours, /^Dinner/)).toBe(true);
  });
  expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Dinner/);
  await waitFor(() => {
    expect(
      view.queryByRole("button", { name: "1 more event later" }),
    ).toBeNull();
  });
});

test("says how many events are earlier and follows the scrolling", async () => {
  vi.setSystemTime(new Date("2027-03-17T18:00:00"));
  const { view, hours } = await openDay([
    event("Swim", "17", "06:00", "07:00"),
    event("School", "17", "08:00", "09:00"),
  ]);
  const earlier = await view.findByRole("button", {
    name: "2 more events earlier",
  });
  await fireEvent.click(earlier);
  await waitFor(() => {
    expect(inView(hours, /^School/)).toBe(true);
  });
  // By hand, too.
  hours.scrollTop = 0;
  await waitFor(() => {
    expect(view.queryByRole("button", { name: /earlier/ })).toBeNull();
  });
});
