import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { club, Fake, newEvent, place } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

async function open(width: number, height: number) {
  await page.viewport(width, height);
  const fake = new Fake();
  fake.calendars.push(place(club, "added", "Club", "red"));
  const view = fake.open();
  // As in Hub, where the page is as high as the window.
  view.container.style.height = `${String(height)}px`;
  document.body.style.margin = "0";
  const form = await newEvent(view);
  return { view, form };
}
const box = (item: Element) => item.getBoundingClientRect();
function parent(item: Element | undefined) {
  if (!item?.parentElement) throw new Error("Not on the page");
  return item.parentElement;
}
const bar = (form: HTMLElement) => {
  const save = [...form.querySelectorAll("button")].find(
    ({ type }) => type === "submit",
  );
  return parent(save);
};
/** What Tab reaches, in its order. */
const stops = (form: HTMLElement) =>
  [
    ...form.querySelectorAll<HTMLElement>(
      "input, textarea, button, [role=combobox]",
    ),
  ].filter((item) => item.tabIndex >= 0 && item.offsetHeight > 0);

test.each([
  [390, 640],
  [320, 568],
])("keeps Save in view on a phone of %s by %s", async (width, height) => {
  const { view, form } = await open(width, height);
  const save = view.getByRole("button", { name: "Save" });
  const cancel = view.getByRole("button", { name: "Cancel" });
  await waitFor(() => {
    expect(box(save).bottom).toBeLessThanOrEqual(height);
  });
  expect(box(cancel).bottom).toBeLessThanOrEqual(height);
  // They are last, as before, so that what is seen last is also reached last.
  expect(stops(form).slice(-2)).toEqual([save, cancel]);
  // At the end of the form nothing is left behind them.
  const section = parent(form);
  section.scrollTop = section.scrollHeight;
  expect(box(view.getByLabelText("Notes")).bottom).toBeLessThanOrEqual(
    box(bar(form)).top,
  );
  expect(box(save).bottom).toBeLessThanOrEqual(height);
  expect(section.scrollWidth).toBe(section.clientWidth);
  expect(await axeViolations(view.container)).toEqual([]);
});

test("Tab never leads behind Save, also in the little room above a keyboard", async () => {
  const { form } = await open(390, 330);
  const items = stops(form);
  items[0]?.focus();
  const reached = new Set<Element>();
  for (let n = 0; n < 40 && !reached.has(items.at(-1) as Element); n++) {
    const on = document.activeElement as HTMLElement;
    reached.add(on);
    if (!bar(form).contains(on))
      expect(box(on).top, on.outerHTML).toBeLessThan(box(bar(form)).top);
    if (!bar(form).contains(on) && box(on).height < 150)
      expect(box(on).bottom, on.outerHTML).toBeLessThanOrEqual(
        box(bar(form)).top + 0.5,
      );
    await userEvent.keyboard("{Tab}");
  }
  expect(reached.size).toBeGreaterThan(8);
});

test("a keyboard over the page lifts Save and the field above it", async () => {
  const { view, form } = await open(390, 640);
  const where = view.getByLabelText("Place");
  where.focus();
  const seen = window.visualViewport;
  if (!seen) throw new Error("No visual viewport");
  const height = vi.spyOn(seen, "height", "get").mockReturnValue(340);
  seen.dispatchEvent(new Event("resize"));
  const save = view.getByRole("button", { name: "Save" });
  await waitFor(() => {
    expect(box(save).bottom).toBeLessThanOrEqual(340);
  });
  expect(box(save).top).toBeGreaterThan(200);
  await waitFor(() => {
    expect(box(where).bottom).toBeLessThanOrEqual(box(bar(form)).top);
  });
  // The end of the form can be reached too.
  const section = parent(form);
  section.scrollTop = section.scrollHeight;
  expect(box(view.getByLabelText("Notes")).bottom).toBeLessThanOrEqual(
    box(bar(form)).top,
  );
  height.mockReturnValue(640);
  seen.dispatchEvent(new Event("resize"));
  await waitFor(() => {
    expect(box(save).bottom).toBeGreaterThan(560);
  });
});

// An iPhone at Safari's page zoom of 150 %, for larger text. It raises the scale as two fingers do.
test("at 150 percent the keyboard leaves Save and the field in view", async () => {
  const { view, form } = await open(268, 476);
  const where = view.getByLabelText("Place");
  where.focus();
  const seen = window.visualViewport;
  if (!seen) throw new Error("No visual viewport");
  vi.spyOn(seen, "scale", "get").mockReturnValue(1.5);
  vi.spyOn(seen, "height", "get").mockReturnValue(256);
  seen.dispatchEvent(new Event("resize"));
  const save = view.getByRole("button", { name: "Save" });
  await waitFor(() => {
    expect(box(save).bottom).toBeLessThanOrEqual(256);
  });
  await waitFor(() => {
    expect(box(where).bottom).toBeLessThanOrEqual(box(bar(form)).top);
  });
  expect(box(where).top).toBeGreaterThanOrEqual(0);
  // Two fingers on top of that show a part of the page, and Save does not follow them.
  vi.spyOn(seen, "scale", "get").mockReturnValue(3);
  vi.spyOn(seen, "width", "get").mockReturnValue(134);
  vi.spyOn(seen, "height", "get").mockReturnValue(128);
  seen.dispatchEvent(new Event("resize"));
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(box(save).bottom).toBeGreaterThan(200);
});

test("Save does not take the room of a very low page", async () => {
  // A phone on its side with a keyboard.
  const { form } = await open(540, 150);
  await waitFor(() => {
    expect(getComputedStyle(bar(form)).position).toBe("static");
  });
});

test("the calendar is right below the times", async () => {
  const { view, form } = await open(390, 640);
  const of = (name: string) => box(view.getByRole("radiogroup", { name })).top;
  expect(of("Calendar")).toBeGreaterThan(box(view.getByLabelText("Ends at")).bottom);
  expect(of("Calendar")).toBeLessThan(
    box(view.getByRole("combobox", { name: "Repeats" })).top,
  );
  expect(form.textContent).toContain("Only you see this event in Stube.");
  await fireEvent.click(view.getByRole("radio", { name: "Household" }));
  expect(form.textContent).not.toContain("Only you see this event in Stube.");
});
