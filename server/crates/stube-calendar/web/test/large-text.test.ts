import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import "../../../../../web/packages/tokens/dist/fonts.css";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import { touch } from "../../../../../web/packages/ui/test/browser/touch.ts";
import { loadTexts } from "../src/texts/index.ts";
import { calendar, Fake, newEvent, occurrence } from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await document.fonts.load('550 14px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  await touch(false);
  await loadTexts("en");
  vi.useRealTimers();
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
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

/** As in a browser set to a larger font, which also widens every `rem`. */
function largeBrowserFont(scale = 2) {
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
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

test("the_hours_leave_room_for_the_events_in_a_browser_with_large_text", async () => {
  largeBrowserFont();
  const root = await open(320, "Tag", "de");
  const clock = find(root, ".clock");
  expect(box(clock).width).toBeLessThanOrEqual(100);
  for (const hour of clock.querySelectorAll(".day span"))
    expect(words(hour).left).toBeGreaterThanOrEqual(box(clock).left);
  expect(box(find(root, ".column")).width).toBeGreaterThan(
    1.5 * box(clock).width,
  );
  const section = find(root, "section");
  expect(section.scrollWidth).toBe(section.clientWidth);
});

test("a_phone_keeps_the_date_in_one_line_and_a_short_bar_with_large_text", async () => {
  largeBrowserFont();
  const root = await open(320, "Tag", "de");
  const title = find(root, "h2");
  const line = parseFloat(getComputedStyle(title).lineHeight);
  expect(words(title).height).toBeLessThan(1.5 * line);
  const add = within(root).getByRole("button", { name: "Neuer Termin" });
  const now = within(root).getByRole("button", { name: "Heute" });
  expect(box(add).top).toBeLessThan(box(now).bottom);
  expect(box(add).right).toBeLessThanOrEqual(304);
  expect(box(find(root, "header")).height).toBeLessThan(320);
});

test("a_week_leaves_its_width_to_the_days_with_large_text", async () => {
  const usual = await open(1040, "Woche", "de");
  expect(usual.querySelector("aside")).not.toBeNull();
  cleanup();
  largeBrowserFont();
  const root = await open(1040, "Woche", "de");
  expect(root.querySelector("aside")).toBeNull();
  const day = find(root, ".column");
  expect(box(day).width).toBeGreaterThan(box(find(root, ".clock")).width);
  expect(box(find(day, ".head")).height).toBeLessThanOrEqual(104);
});

test("save_stays_at_the_end_of_the_form_where_large_text_needs_the_page", async () => {
  await page.viewport(320, 640);
  const view = new Fake().open();
  view.container.style.width = "320px";
  view.container.style.height = "640px";
  const form = await newEvent(view);
  const bar = find(form, ".actions:last-child");
  expect(getComputedStyle(bar).position).toBe("sticky");
  largeBrowserFont();
  expect(getComputedStyle(bar).position).toBe("static");
});

test("a_new_event_is_a_plus_only_where_its_words_do_not_fit_beside_the_steps", async () => {
  await touch(true);
  const root = await open(320, "Tag", "de");
  const add = () => within(root).getByRole("button", { name: "Neuer Termin" });
  const beside = () => {
    const next = within(root).getByRole("button", { name: "Nächster Tag" });
    expect(box(add()).top).toBeLessThan(box(next).bottom);
    expect(box(add()).left).toBeGreaterThanOrEqual(box(next).right);
    const section = find(root, "section");
    expect(section.scrollWidth).toBe(section.clientWidth);
  };
  await waitFor(() => {
    expect(add().querySelector("svg")).not.toBeNull();
  });
  expect(box(add()).width).toBeGreaterThanOrEqual(44);
  beside();

  await page.viewport(390, 740);
  root.style.width = "390px";
  await waitFor(() => {
    expect(add().querySelector("svg")).toBeNull();
  });
  expect(box(add()).width).toBeGreaterThan(words(add()).width);
  beside();

  root.style.width = "320px";
  await waitFor(() => {
    expect(add().querySelector("svg")).not.toBeNull();
  });
  beside();
});

test("the_words_of_an_event_go_below_their_name_where_both_do_not_fit", async () => {
  await page.viewport(320, 740);
  await loadTexts("de");
  const fake = new Fake();
  fake.days = [
    occurrence("Chorprobe", "2027-03-17T19:30:00", "2027-03-17T21:00:00"),
  ];
  const at = (time: string) => ({
    date_time: `2027-03-17T${time}:00`,
    time_zone: "Europe/Berlin",
  });
  fake.event = () =>
    Response.json({
      etag: '"one"',
      ical: "",
      has_reminder: true,
      event: {
        calendar,
        title: "Chorprobe",
        start: at("19:30"),
        end: at("21:00"),
        repeat: { frequency: "weekly", interval: 1, weekdays: ["we"] },
        reminders: [{ id: 0, minutes_before_start: 60 }],
        location: "Gemeindehaus",
        notes: null,
      },
    });
  const view = fake.open("de");
  document.body.style.margin = "0";
  view.container.style.width = "320px";
  await fireEvent.click(await view.findByRole("button", { name: /Chorprobe/ }));
  const article = await view.findByRole("article");
  const [name, value] = [find(article, "dt"), find(article, "dd")];
  expect(box(value).left).toBeGreaterThan(box(name).right);
  largeBrowserFont();
  await waitFor(() => {
    expect(box(value).top).toBeGreaterThanOrEqual(box(name).bottom);
    expect(box(value).left).toBe(box(name).left);
  });
});
