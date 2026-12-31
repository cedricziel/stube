import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { action, Fake, newEvent, occurrence } from "./fake.ts";

const clock = (time: string) => {
  vi.setSystemTime(new Date(`2027-03-17T${time}:00`));
};
beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  clock("13:20");
  // Wide enough that a day has no list below the hours, which would name each event again.
  await page.viewport(700, 740);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

type View = ReturnType<Fake["open"]>;
async function open() {
  const fake = new Fake();
  fake.days = [
    occurrence("Clinic", "2027-03-17T08:00:00", "2027-03-17T09:00:00"),
    occurrence("Early", "2027-03-18T08:00:00", "2027-03-18T09:00:00"),
  ];
  const view = fake.open();
  await fireEvent.click(view.getByRole("radio", { name: "Day" }));
  await view.findByRole("button", { name: /^Clinic/ });
  return { fake, view };
}
/** The time at the top of the hours, in hours. */
const top = (view: View) => {
  const hours = view.getByRole("region", { name: "Hours" });
  const day = hours.querySelector("[data-hours]");
  return (hours.scrollTop / (day?.clientHeight ?? 1)) * 24;
};
const press = (view: View, name: string) =>
  fireEvent.click(view.getByRole("button", { name }));
const starts = (view: View) =>
  ["Starts on", "Starts at"].map(
    (label) => (view.getByLabelText(label) as HTMLInputElement).value,
  );

test("today opens an hour before now, another day in the morning", async () => {
  const { view } = await open();
  expect(top(view)).toBeCloseTo(12.33, 1);
  await press(view, "Next day");
  await view.findByRole("button", { name: /^Early/ });
  // An hour before the first event of that day.
  expect(top(view)).toBeCloseTo(7, 1);
  await press(view, "Today");
  await view.findByRole("button", { name: /^Clinic/ });
  await waitFor(() => {
    expect(top(view)).toBeCloseTo(12.33, 1);
  });
});

test("a person who comes back is left where they were until they choose Today", async () => {
  const { fake, view } = await open();
  view.getByRole("region", { name: "Hours" }).scrollTop = 200;
  const before = top(view);
  clock("20:00");
  const asked = fake.asked.length;
  document.dispatchEvent(new Event("visibilitychange"));
  await waitFor(() => {
    expect(fake.asked.length).toBeGreaterThan(asked);
  });
  await action(view, "Refresh");
  expect(top(view)).toBeCloseTo(before, 2);
  // Today is the chosen day already, and the button still leads to now.
  await press(view, "Today");
  await waitFor(() => {
    expect(top(view)).toBeGreaterThan(before + 3);
  });
});

test("the line of the present time does not cross out an event", async () => {
  const { fake, view } = await open();
  fake.days = [
    occurrence("Call", "2027-03-17T13:00:00", "2027-03-17T15:00:00"),
  ];
  await action(view, "Refresh");
  const call = await view.findByRole("button", { name: /^Call/ });
  const line = view.container.querySelector<HTMLElement>(".now");
  if (!line) throw new Error("No line");
  // Painted before the event, and so behind it.
  expect(getComputedStyle(line).zIndex).toBe("auto");
  expect(
    line.compareDocumentPosition(call) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  // Its dot is above the event and ends before the words.
  const text = call.querySelector(".text")?.getBoundingClientRect().left ?? 0;
  const dot = parseFloat(getComputedStyle(line, "::before").width);
  expect(line.getBoundingClientRect().left + dot).toBeLessThanOrEqual(text + 1);
});

test("New event starts at the next full hour of today", async () => {
  const { view } = await open();
  await newEvent(view);
  expect(starts(view)).toEqual(["2027-03-17", "14:00"]);
  await press(view, "Cancel");
  // The hour that has begun is the last one of today.
  clock("23:40");
  await newEvent(view);
  expect(starts(view)).toEqual(["2027-03-17", "23:00"]);
  await press(view, "Cancel");
  await press(view, "Next day");
  await newEvent(view);
  expect(starts(view)).toEqual(["2027-03-18", "09:00"]);
});
