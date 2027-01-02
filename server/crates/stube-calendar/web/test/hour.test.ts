import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { pressAndHold } from "../../../../../web/packages/ui/test/browser/touch.ts";
import { emptyDraft } from "../src/form.ts";
import { calendar, edit, Fake, newEvent, occurrence, own } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

type As = "Day" | "Work week" | "Week";
const VIEWS = ["Day", "Work week", "Week"] as const;

async function open(as: As, fake = new Fake()) {
  await page.viewport(1000, 740);
  fake.days = [
    occurrence("Dentist", "2027-03-17T15:00:00", "2027-03-17T16:00:00", {
      calendar: own,
    }),
  ];
  const view = fake.open();
  await fireEvent.click(await view.findByRole("radio", { name: as }));
  await view.findByRole("button", { name: /^Dentist/ });
  return view;
}
type View = Awaited<ReturnType<typeof open>>;

const column = (date: string) => {
  const found = document.querySelector<HTMLElement>(`[data-hours="${date}"]`);
  if (!found) throw new Error(`no hours of ${date}`);
  return found;
};
/** Clicks a day at a time, such as 13.75 for a quarter to two. */
async function clickAt(date: string, hour: number) {
  const { height, width } = column(date).getBoundingClientRect();
  await userEvent.click(column(date), {
    position: { x: width - 4, y: (height * hour) / 24 },
  });
}
const values = (view: View, type: string) =>
  [...view.container.querySelectorAll<HTMLInputElement>(`input[type=${type}]`)]
    .map(({ value }) => value)
    .slice(0, 2);
const form = (view: View) => view.queryByRole("form", { name: "New event" });

test.each(VIEWS)(
  "opens the form at the hour that was chosen in %s",
  async (as) => {
    const view = await open(as);
    const day = as === "Day" ? "2027-03-17" : "2027-03-18";
    await clickAt(day, 13.75);
    await view.findByRole("form", { name: "New event" });
    expect(values(view, "date")).toEqual([day, day]);
    expect(values(view, "time")).toEqual(["13:00", "14:00"]);
    expect(
      (view.getByRole("radio", { name: "Private" }) as HTMLInputElement)
        .checked,
    ).toBe(true);
  },
);

test("ends at midnight after 23:00", async () => {
  const view = await open("Week");
  await clickAt("2027-03-18", 23.5);
  await view.findByRole("form", { name: "New event" });
  expect(values(view, "date")).toEqual(["2027-03-18", "2027-03-19"]);
  expect(values(view, "time")).toEqual(["23:00", "00:00"]);
});

test.each([
  ["Europe/Berlin", "2027-03-28"],
  ["America/New_York", "2027-03-14"],
])("opens the hour after the missing one in %s", (zone, day) => {
  const times = (start: string) => {
    const { startTime, endTime, lastStart } = emptyDraft(day, zone, start);
    expect(lastStart).toEqual([day, startTime]);
    return [startTime, endTime];
  };
  expect(times("02:00")).toEqual(["03:00", "04:00"]);
  // An hour later is not two o'clock in that night.
  expect(times("01:00")).toEqual(["01:00", "03:00"]);
  expect(times("00:00")).toEqual(["00:00", "01:00"]);
  expect(times("03:00")).toEqual(["03:00", "04:00"]);
});

test("an event above the hour still opens itself", async () => {
  const fake = new Fake();
  fake.event = () =>
    Response.json({ etag: '"now"', event: null, has_reminder: false });
  const view = await open("Week", fake);
  await userEvent.click(view.getByRole("button", { name: /^Dentist/ }));
  await waitFor(() => {
    expect(view.queryByRole("region", { name: "Hours" })).toBeNull();
  });
  expect(form(view)).toBeNull();
});

test("a click that closes a menu does nothing else", async () => {
  const view = await open("Week");
  const { height, width } = column("2027-03-18").getBoundingClientRect();
  const position = { x: width - 4, y: (height * 13) / 24 };
  await userEvent.click(column("2027-03-18"), { button: "right", position });
  expect(document.querySelector("[role=menu]:popover-open")).toBeTruthy();
  await clickAt("2027-03-16", 13);
  expect(document.querySelector("[role=menu]:popover-open")).toBeNull();
  expect(form(view)).toBeNull();
  await clickAt("2027-03-16", 13);
  await view.findByRole("form", { name: "New event" });
});

test("press and hold opens the menu and not the form", async () => {
  const view = await open("Week");
  await pressAndHold(column("2027-03-18"));
  expect(document.querySelector("[role=menu]:popover-open")).toBeTruthy();
  expect(form(view)).toBeNull();
});

test("nothing opens for someone who can change no calendar", async () => {
  const fake = new Fake();
  fake.calendars = fake.calendars.map((one) => ({ ...one, can_change: false }));
  const view = await open("Week", fake);
  await clickAt("2027-03-18", 13);
  expect(form(view)).toBeNull();
});

test("adds no tab stop and no name for empty hours", async () => {
  const view = await open("Week");
  const free = column("2027-03-18");
  expect(free.childElementCount).toBe(0);
  for (const name of ["role", "tabindex", "aria-label", "title"])
    expect(free.hasAttribute(name)).toBe(false);
  // The days, and the one event.
  const hours = view.getByRole("region", { name: "Hours" });
  expect(hours.querySelectorAll("button")).toHaveLength(8);
});

test.each([...VIEWS, "Month"] as const)(
  "New event starts on the chosen day in %s",
  async (as) => {
    const view = await open("Day");
    await fireEvent.click(view.getByRole("radio", { name: as }));
    if (as === "Day")
      await fireEvent.click(view.getByRole("button", { name: "Next day" }));
    else {
      const today = await waitFor(() => {
        const found = document.querySelector<HTMLElement>(
          'button[data-day="2027-03-17"], [data-day="2027-03-17"] button',
        );
        if (!found) throw new Error("no Wednesday");
        return found;
      });
      today.focus();
      await userEvent.keyboard("{ArrowRight}");
    }
    await newEvent(view);
    expect(values(view, "date")[0]).toBe("2027-03-18");
    expect(values(view, "time")[0]).toBe("09:00");
  },
);

/** The event, or the button that counts it, is on the screen below what stays above the hours. */
function inView(target: HTMLElement) {
  const hours = target.closest(".hours");
  const above = hours?.querySelector(".above")?.getBoundingClientRect();
  const { top, bottom } = target.getBoundingClientRect();
  expect(top).toBeGreaterThanOrEqual(above?.bottom ?? 0);
  expect(bottom).toBeLessThanOrEqual(
    hours?.getBoundingClientRect().bottom ?? 0,
  );
}
const other = "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b99";
const late = (title: string, more: object = {}) =>
  occurrence(title, "2027-03-17T22:00:00", "2027-03-17T23:00:00", {
    calendar: own,
    ...more,
  });

async function saveNew(view: View, title: string) {
  await newEvent(view);
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: title },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
}

test.each(VIEWS)("shows a new event after it is saved in %s", async (as) => {
  const fake = new Fake();
  const view = await open(as, fake);
  fake.event = () => {
    fake.days.push(late("Cinema", { id: other }));
    return Response.json({ id: other, etag: '"new"' }, { status: 201 });
  };
  await saveNew(view, "Cinema");
  const saved = await view.findByRole("button", { name: /^Cinema/ });
  await waitFor(() => {
    inView(saved);
  });
  expect(document.activeElement).toBe(
    view.getByRole("button", { name: "New event" }),
  );
  expect(saved.getAttribute("aria-current")).toBeNull();
});

test("shows the number that counts a saved event which has no room", async () => {
  const fake = new Fake();
  const view = await open("Week", fake);
  fake.event = () => {
    for (const n of [1, 2, 3, 4])
      fake.days.push(late(`Lesson ${String(n)}`, { id: other + String(n) }));
    return Response.json({ id: other + "4", etag: '"new"' }, { status: 201 });
  };
  await saveNew(view, "Lesson 4");
  const more = await view.findByRole("button", { name: /^2 more on/ });
  await waitFor(() => {
    inView(more);
  });
  expect(view.queryByRole("dialog")).toBeNull();
});

test.each(["saved", "moved"])("shows an event after it is %s", async (how) => {
  const fake = new Fake();
  const view = await open("Week", fake);
  const moment = (hour: string) => ({
    date_time: `2027-03-17T${hour}:00:00`,
    time_zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
  });
  fake.event = (_, init) => {
    if (!init?.method)
      return Response.json({
        etag: '"now"',
        event: {
          calendar: own,
          title: "Dentist",
          start: moment("15"),
          end: moment("16"),
          repeat: null,
          location: null,
          notes: null,
        },
        has_reminder: false,
      });
    // A move gives it another ID.
    const now = how === "moved" ? { id: other, calendar } : {};
    fake.days = [late("Dentist", now)];
    return Response.json({ ...fake.days[0], etag: '"new"' });
  };
  await fireEvent.click(view.getByRole("button", { name: /^Dentist/ }));
  await edit(view);
  await view.findByRole("form", { name: "Dentist" });
  if (how === "saved") {
    const [start] = view.container.querySelectorAll("input[type=time]");
    if (!start) throw new Error("no start");
    await fireEvent.input(start, { target: { value: "22:00" } });
    await fireEvent.click(view.getByRole("button", { name: "Save" }));
  } else {
    const name = "Move to Household";
    await fireEvent.click(view.getByRole("button", { name }));
    const dialog = await view.findByRole("dialog");
    await fireEvent.click(within(dialog).getByRole("button", { name }));
  }
  await view.findByRole("article", { name: "Dentist" });
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
  const row = await view.findByRole("button", { name: /^Dentist, 22/ });
  await waitFor(() => {
    inView(row);
  });
});

test("a move in the menu leaves the hours where they are", async () => {
  const fake = new Fake();
  const view = await open("Week", fake);
  fake.event = (_, init) => {
    if (!init?.method)
      return Response.json({ etag: '"now"', event: null, has_reminder: false });
    fake.days = [
      occurrence("Dentist", "2027-03-17T15:00:00", "2027-03-17T16:00:00", {
        id: other,
      }),
    ];
    return Response.json({ id: other, calendar, etag: '"new"' });
  };
  const hours = view.getByRole("region", { name: "Hours" });
  hours.scrollTop = 500;
  const before = view.getByRole("button", { name: /^Dentist/ });
  await userEvent.click(before, { button: "right" });
  const name = "Move to Household";
  await fireEvent.click(await view.findByRole("menuitem", { name }));
  const dialog = await view.findByRole("dialog");
  const at = hours.scrollTop;
  await fireEvent.click(within(dialog).getByRole("button", { name }));
  const after = await view.findByRole("button", {
    name: /^Dentist.*Household/,
  });
  inView(after);
  expect(hours.scrollTop).toBe(at);
});
