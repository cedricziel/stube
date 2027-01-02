import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { action, club, Fake, occurrence, own, place } from "./fake.ts";

beforeEach(async () => {
  // Wide enough for the hours of a week, and for a day without a list below them.
  await page.viewport(700, 740);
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
) =>
  occurrence(title, start, end, {
    id: `stube:calendar:event:${String(n++)}`,
    ...more,
  });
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
  // Today opens an hour before now.
  vi.setSystemTime(new Date("2027-03-17T08:30:00"));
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
  await view.findByRole("button", {
    name: /^Night train.*from the day before/,
  });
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
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Lesson 8" }),
  );
  await view.findByText(/Could not open “Lesson 8”/);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("says when events are missing", async () => {
  const fake = busy();
  fake.incomplete = true;
  await page.viewport(1100, 740);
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
  await view.findByRole("article");
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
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

async function openWeek(fake: Fake, as = "Week", locale?: string) {
  const view = fake.open(locale);
  await fireEvent.click(view.getByRole("radio", { name: as }));
  await view.findByRole("region", { name: "Hours" });
  return view;
}
const heads = (view: ReturnType<Fake["open"]>) =>
  [...view.container.querySelectorAll<HTMLElement>("[data-day]")].map((head) =>
    head.dataset["day"]?.slice(-2),
  );

test("starts the week where the person lives", async () => {
  const fake = busy();
  const british = await openWeek(fake);
  expect(heads(british)).toEqual(["15", "16", "17", "18", "19", "20", "21"]);
  expect(british.getByRole("heading", { level: 2 }).textContent).toMatch(
    /^15\s*–\s*21 March 2027$/,
  );
  await waitFor(() => {
    expect(fake.asked.at(-1)?.get("from")).toBe("2027-03-15");
  });
  expect(fake.asked.at(-1)?.get("to")).toBe("2027-03-22");
  cleanup();
  const american = await openWeek(busy(), "Week", "en-US");
  expect(heads(american)).toEqual(["14", "15", "16", "17", "18", "19", "20"]);
});

test("leaves out the locale's weekend", async () => {
  const fake = busy();
  const british = await openWeek(fake, "Work week");
  expect(heads(british)).toEqual(["15", "16", "17", "18", "19"]);
  // Saturday belongs to the same work week. The next one is a week later.
  await fireEvent.click(british.getByRole("button", { name: "Next week" }));
  expect(heads(british)).toEqual(["22", "23", "24", "25", "26"]);
  cleanup();
  const egyptian = await openWeek(busy(), "Work week", "en-EG");
  expect(heads(egyptian)).toEqual(["14", "15", "16", "17", "18"]);
});

test("draws bars over several days", async () => {
  await page.viewport(1100, 740);
  const view = await openWeek(busy());
  const fair = await view.findAllByRole("button", { name: /^Fair/ });
  expect(fair).toHaveLength(3);
  // One title over all three days, and one tab stop. Each day reads it.
  expect(view.getAllByText("Fair")).toHaveLength(1);
  expect(fair.map(({ tabIndex }) => tabIndex)).toEqual([0, -1, -1]);
  const [first, second] = fair.map((bar) => bar.getBoundingClientRect());
  expect(first?.top).toBe(second?.top);
  expect(Math.abs((first?.right ?? 0) - (second?.left ?? 9))).toBeLessThan(2);
  const title = view.getByText("Fair").getBoundingClientRect();
  expect(title.width).toBeGreaterThan(2 * (first?.width ?? 0));
  // Over midnight it is on both days.
  expect(view.getAllByRole("button", { name: /^Night train/ })).toHaveLength(2);
});

const focused = () => document.activeElement as HTMLElement | null;
const press = async (key: string) => {
  const from = focused();
  if (!from) throw new Error("Nothing has the focus");
  await fireEvent.keyDown(from, { key });
};

test("arrow keys move between days", async () => {
  const view = await openWeek(busy());
  const stops = () =>
    view.container.querySelectorAll<HTMLElement>('[data-day][tabindex="0"]');
  expect(stops()).toHaveLength(1);
  stops()[0]?.focus();
  await view.findAllByRole("button", { name: /^Fair/ });
  expect(focused()?.getAttribute("aria-label")).toBe(
    "Wednesday, 17 March 2027, today, 4 events",
  );
  const at = async (key: string, day: string) => {
    await press(key);
    await waitFor(() => {
      expect(focused()?.dataset["day"]).toBe(day);
    });
    expect(stops()).toHaveLength(1);
  };
  await at("ArrowRight", "2027-03-18");
  await at("End", "2027-03-21");
  await at("ArrowRight", "2027-03-22");
  await at("ArrowLeft", "2027-03-21");
  await at("Home", "2027-03-15");
  cleanup();
  // In a work week, the day after Friday is Monday.
  const work = await openWeek(busy(), "Work week");
  work.container.querySelector<HTMLElement>('[data-day="2027-03-17"]')?.focus();
  await press("End");
  await press("ArrowRight");
  await waitFor(() => {
    expect(focused()?.dataset["day"]).toBe("2027-03-22");
  });
});

test("Page Down moves by a week", async () => {
  const view = await openWeek(busy());
  view.container.querySelector<HTMLElement>('[data-day="2027-03-17"]')?.focus();
  await press("PageDown");
  await waitFor(() => {
    expect(focused()?.dataset["day"]).toBe("2027-03-24");
  });
  await press("PageUp");
  await waitFor(() => {
    expect(focused()?.dataset["day"]).toBe("2027-03-17");
  });
});

test("Enter opens the day", async () => {
  const view = await openWeek(busy());
  const day = view.getByRole("button", { name: /^Thursday, 18 March/ });
  // Enter on a button is a click.
  await fireEvent.click(day);
  await waitFor(() => {
    expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
      "Thursday, 18 March 2027",
    );
  });
  expect(focused()).toBe(view.getByRole("region", { name: "Hours" }));
  await view.findByRole("button", { name: /^Night train/ });
});

test("New event starts on the chosen day", async () => {
  const view = await openWeek(busy());
  view.container.querySelector<HTMLElement>('[data-day="2027-03-17"]')?.focus();
  await press("ArrowRight");
  await view.findAllByRole("button", { name: /^Fair/ });
  await fireEvent.click(view.getByRole("button", { name: "New event" }));
  const form = await view.findByRole("form", { name: "New event" });
  const starts = [...form.querySelectorAll<HTMLInputElement>('[type="date"]')];
  expect(starts[0]?.value).toBe("2027-03-18");
});

test("the first view is Day in a narrow window and Week in a wide one", async () => {
  const open = async (width: number) => {
    cleanup();
    await page.viewport(width, 740);
    const fake = busy();
    fake.last = undefined;
    const view = fake.open();
    await view.findByRole("region", { name: "Hours" });
    return heads(view).length;
  };
  expect(await open(360)).toBe(0);
  expect(await open(1100)).toBe(7);
});

test.each([600, 860])("Week fits %s pixels", async (width) => {
  await page.viewport(width, 740);
  const view = await openWeek(busy());
  await view.findAllByRole("button", { name: /^Fair/ });
  for (const label of ["Calendar", "Hours"]) {
    const box = view.getByRole("region", { name: label });
    expect(box.scrollWidth).toBeLessThanOrEqual(box.clientWidth);
  }
  for (const scheme of ["light", "dark"]) {
    document.documentElement.dataset["scheme"] = scheme;
    expect(await axeViolations(view.container)).toEqual([]);
  }
  delete document.documentElement.dataset["scheme"];
});

test("the hours start high in a narrow window", async () => {
  await page.viewport(360, 740);
  const fake = busy();
  fake.last = "day";
  const view = fake.open();
  const hours = await view.findByRole("region", { name: "Hours" });
  const button = (name: string) => view.queryByRole("button", { name });
  await waitFor(() => {
    expect(button("Import")).toBeNull();
  });
  expect(button("Refresh")).toBeNull();
  const top = (element: HTMLElement | null) =>
    Math.round(element?.getBoundingClientRect().top ?? -1);
  expect(top(button("New event"))).toBe(top(button("Today")));
  // Three lines: the day with the calendars, the way to other days, and the views.
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe(
    "Wed 17 Mar",
  );
  const title = view.getByRole("heading", { level: 2 }).getBoundingClientRect();
  const calendars = (
    await view.findByRole("button", { name: "Calendars" })
  ).getBoundingClientRect();
  expect(calendars.top).toBeLessThan(title.bottom);
  expect(calendars.bottom).toBeGreaterThan(title.top);
  expect(view.queryByText(/Local time/)).toBeNull();
  expect(top(hours)).toBeLessThan(190);
  expect(await axeViolations(view.container)).toEqual([]);

  // Both are in the menu, for the keyboard too.
  const menu = view.getByRole("button", { name: "More actions" });
  menu.focus();
  await fireEvent.keyDown(menu, { key: "ArrowDown" });
  const [first, second] = await view.findAllByRole("menuitem");
  expect(first?.textContent.trim()).toBe("Import");
  expect(second?.textContent.trim()).toBe("Refresh");
  const asked = fake.asked.length;
  if (second) await fireEvent.click(second);
  await waitFor(() => {
    expect(fake.asked.length).toBeGreaterThan(asked);
  });
  // Back from the import, the focus is where it was opened.
  await action(view, "Import");
  await fireEvent.click(await view.findByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("aria-label")).toBe(
      "More actions",
    );
  });

  // When nothing can be shown, only the way to try again is left.
  fake.denied = 403;
  await action(view, "Refresh");
  await view.findByRole("button", { name: "Refresh" });
  expect(button("More actions")).toBeNull();
});
