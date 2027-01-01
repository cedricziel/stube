import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import "../../../../../web/packages/tokens/dist/fonts.css";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import { loadTexts } from "../src/texts/index.ts";
import { Fake, newEvent, occurrence } from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await document.fonts.load('550 14px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  document.documentElement.style.removeProperty("--text-scale");
  await page.viewport(360, 740);
});

/** Where the words of `item` are, not its box. */
function words(item: Element) {
  const range = document.createRange();
  range.selectNodeContents(item);
  return range.getBoundingClientRect();
}
const box = (item: Element) => item.getBoundingClientRect();
function find(root: ParentNode, selector: string) {
  const found = root.querySelector(selector);
  if (!found) throw new Error(`No ${selector}`);
  return found;
}
async function open(width: number, as: string, locale = "en") {
  await page.viewport(width, 740);
  await loadTexts(locale);
  const fake = new Fake();
  fake.days = [
    occurrence("Dentist", "2027-03-17T11:00:00", "2027-03-17T12:00:00"),
  ];
  const view = fake.open(locale);
  view.container.style.width = `${String(width)}px`;
  document.body.style.margin = "0";
  await fireEvent.click(await view.findByRole("radio", { name: as }));
  await waitFor(() => {
    expect(view.container.textContent).toContain("Dentist");
  });
  return view.container;
}

/** How far the corners of the digits are from the middle of the circle, 1 being its edge. */
function reach(number: Element) {
  const circle = box(number);
  const text = words(number);
  const size = parseFloat(getComputedStyle(number).fontSize);
  const x = Math.max(
    text.right - (circle.left + circle.right) / 2,
    (circle.left + circle.right) / 2 - text.left,
  );
  // Digits are about 0.7 of the size high, in the middle of their line.
  return Math.hypot(
    x / (circle.width / 2),
    (0.35 * size) / (circle.height / 2),
  );
}

test.each([
  [320, "Week"],
  [390, "Week"],
  [390, "Month"],
  [900, "Week"],
])("today_is_readable_on_its_circle at %i, %s", async (width, as) => {
  const root = await open(width, as);
  const today = () =>
    find(root, width < 560 ? "td.today button" : ".today .number");
  const { width: normal, height } = box(today());
  expect([normal, height]).toEqual(width < 560 ? [24, 24] : [24, 20]);
  for (const scale of [1.3, 2]) {
    largeText(scale);
    expect(reach(today()), String(scale)).toBeLessThanOrEqual(1);
  }
  if (width < 560) return;
  const head = find(root, ".column:has(.today)");
  expect(words(find(head, ".weekday")).bottom).toBeLessThanOrEqual(
    box(today()).top + 1,
  );
});

test.each(["en", "de"])(
  "an_hour_stays_beside_the_line in %s",
  async (locale) => {
    const root = await open(390, locale === "de" ? "Tag" : "Day", locale);
    const clock = find(root, ".clock");
    expect(box(clock).width).toBe(56);
    for (const scale of [1.3, 2]) {
      largeText(scale);
      for (const hour of clock.querySelectorAll(".day span")) {
        expect(words(hour).right).toBeLessThanOrEqual(box(clock).right);
        expect(words(hour).left).toBeGreaterThanOrEqual(box(clock).left);
      }
    }
  },
);

test("a_date_and_its_time_do_not_touch", async () => {
  await page.viewport(390, 740);
  const view = new Fake().open();
  view.container.style.width = "390px";
  const form = await newEvent(view);
  const day = () => box(within(form).getByLabelText("Starts on"));
  const time = () => box(within(form).getByLabelText("Starts at"));
  expect(time().top).toBe(day().top);
  largeText();
  expect(time().top).toBeGreaterThanOrEqual(day().bottom);
});
