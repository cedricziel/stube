import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { Fake, id, newEvent, occurrence, own, place } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const other = id.replace("10", "20");
const third = id.replace("10", "30");
const gone = "This event is not in the calendar any more.";

function household() {
  const fake = new Fake();
  fake.days = [
    occurrence("Pickup", "2027-05-11T09:00:00", "2027-05-11T09:30:00", {
      id: "stube:calendar:event:" + other,
    }),
    occurrence("Dentist", "2027-05-11T14:30:00", "2027-05-11T15:15:00", {
      calendar: own,
    }),
  ];
  return fake;
}

const marked = (view: ReturnType<Fake["open"]>) => [
  ...view.container.querySelectorAll<HTMLElement>(
    '[data-event][aria-current="true"]',
  ),
];
const chosen = (view: ReturnType<Fake["open"]>) => marked(view)[0]?.textContent;
const focused = () => document.activeElement?.textContent.trim();

test("a_link_opens_the_day_with_the_event_chosen", async () => {
  const view = household().open("en-GB", `/event/${id}?day=2027-05-11`);
  await waitFor(() => {
    expect(focused()).toBe("Dentist");
  });
  expect(chosen(view)?.trim()).toBe("Dentist");
  expect(view.getByRole("heading", { level: 3 }).textContent).toBe(
    "Tuesday, 11 May 2027",
  );
  expect(view.queryByRole("alert")).toBeNull();
  expect(await axeViolations(view.container)).toEqual([]);
});

test("a link to a day of another time zone opens the day here", async () => {
  // The last day in view of May: the event is on 1 June here.
  const fake = household();
  fake.days = [
    occurrence("Call", "2027-06-01T00:30:00", "2027-06-01T01:00:00"),
  ];
  const view = fake.open("en-GB", `/event/${id}?day=2027-05-31`);
  await waitFor(() => {
    expect(focused()).toBe("Call");
  });
  expect(view.getByRole("heading", { level: 2 }).textContent).toBe("Jun 2027");
});

test("a_foreign_and_a_deleted_event_say_the_same", async () => {
  const texts = [];
  for (const missing of [
    "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b98",
    "0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b99",
  ]) {
    const view = household().open("en-GB", `/event/${missing}?day=2027-05-11`);
    expect((await view.findByRole("alert")).textContent).toBe(gone);
    expect(chosen(view)).toBeUndefined();
    texts.push(view.container.textContent);
    cleanup();
  }
  expect(texts[0]).toBe(texts[1]);
});

test("an event that moved to another day is not called gone", async () => {
  const fake = household();
  fake.event = () => Response.json({ etag: '"tag"', event: null });
  const view = fake.open("en-GB", `/event/${id}?day=2027-05-20`);
  expect((await view.findByRole("alert")).textContent).toBe(
    "This event is not on that day any more.",
  );
});

test("a link without a day finds it", async () => {
  const fake = household();
  const start = { date_time: "2027-05-11T14:30:00", time_zone: "Etc/UTC" };
  fake.event = () => Response.json({ etag: '"tag"', event: { start } });
  const view = fake.open("en-GB", `/event/${id}`);
  await waitFor(() => {
    expect(chosen(view)?.trim()).toBe("Dentist");
  });
});

test("back_returns_to_the_month", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByText("No events on this day");
  // The launcher opens the event in the window that is there.
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await waitFor(() => {
    expect(focused()).toBe("Dentist");
  });
  fake.ctx.navigate("/");
  await waitFor(() => {
    expect(chosen(view)).toBeUndefined();
  });
  expect(view.getByRole("grid")).toBeTruthy();
  expect(view.getByText("Dentist", { selector: "button" })).toBeTruthy();
});

test("a link shows a calendar that was hidden", async () => {
  await page.viewport(1100, 800);
  const fake = household();
  const view = fake.open();
  await fireEvent.click(await view.findByRole("checkbox", { name: "Private" }));
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await waitFor(() => {
    expect(chosen(view)?.trim()).toBe("Dentist");
  });
});

test("another day is no longer about the event", async () => {
  const fake = household();
  const view = fake.open("en-GB", `/event/${id}?day=2027-05-11`);
  await waitFor(() => {
    expect(chosen(view)?.trim()).toBe("Dentist");
  });
  await fireEvent.click(view.getByRole("button", { name: "Next month" }));
  expect(fake.ctx.route.path).toBe("/");
  await view.findByText("No events on this day");
  // The same link works again.
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await waitFor(() => {
    expect(chosen(view)?.trim()).toBe("Dentist");
  });
});

test("what a person typed is asked about before a link opens", async () => {
  const fake = household();
  const view = fake.open();
  await newEvent(view);
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Party" },
  });
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await fireEvent.click(await view.findByRole("button", { name: "Discard" }));
  await waitFor(() => {
    expect(chosen(view)?.trim()).toBe("Dentist");
  });
  expect(fake.ctx.route.path).toBe(`/event/${id}`);
});

/** Waits until the link led to the event `title`, which has the focus last. */
const arrived = (view: ReturnType<Fake["open"]>, title: string) =>
  waitFor(() => {
    expect(marked(view)[0]?.getAttribute("aria-label")).toMatch(
      new RegExp(`^${title}`),
    );
    expect(document.activeElement).toBe(marked(view)[0]);
  });

/** Opens a link to `on` in the view that was used last, once its event has the focus. */
async function follow(fake: Fake, last: string, on: string) {
  fake.last = last;
  const view = fake.open("en-GB", `/event/${id}?day=${on}`);
  await waitFor(() => {
    expect(document.activeElement).toBe(marked(view)[0]);
    expect(marked(view)).toHaveLength(1);
  });
  return view;
}
const shownAs = (view: ReturnType<Fake["open"]>) =>
  view.getByRole("radio", { checked: true }).getAttribute("value");

/** The event is on the screen, below what stays above the hours. */
function inView(view: ReturnType<Fake["open"]>) {
  const hours = view.getByRole("region", { name: "Hours" });
  const box = marked(view)[0]?.getBoundingClientRect();
  const above = hours.querySelector(".above")?.getBoundingClientRect();
  expect(box?.top).toBeGreaterThanOrEqual(above?.bottom ?? 0);
  expect(box?.bottom).toBeLessThanOrEqual(hours.getBoundingClientRect().bottom);
}

for (const last of ["day", "week", "work"])
  test(`a link opens in the view that was used last: ${last}`, async () => {
    await page.viewport(900, 740);
    const fake = household();
    fake.days = [
      occurrence("Breakfast", "2027-05-11T07:00:00", "2027-05-11T07:30:00", {
        id: "stube:calendar:event:" + other,
      }),
      occurrence("Concert", "2027-05-11T22:00:00", "2027-05-11T23:00:00"),
    ];
    const view = await follow(fake, last, "2027-05-11");
    expect(shownAs(view)).toBe(last);
    expect(marked(view)[0]?.getAttribute("aria-label")).toMatch(/^Concert, 22/);
    inView(view);
    expect(await axeViolations(view.container)).toEqual([]);
  });

test("a link to the weekend shows the whole week, for this visit only", async () => {
  await page.viewport(900, 740);
  const fake = household();
  // A Saturday, and a Tuesday.
  fake.days.push(
    occurrence("Fair", "2027-05-15T10:00:00", "2027-05-15T11:00:00", {
      id: "stube:calendar:event:" + third,
    }),
  );
  fake.last = "work";
  const view = fake.open("en-GB", `/event/${third}?day=2027-05-15`);
  await arrived(view, "Fair");
  expect(shownAs(view)).toBe("week");
  inView(view);
  // The next link is in their own view again, and so is the next visit.
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await arrived(view, "Dentist");
  expect(shownAs(view)).toBe("work");
  cleanup();
  fake.ctx.navigate("/");
  expect(shownAs(fake.open())).toBe("work");
});

test("a link marks one day of a repeating event", async () => {
  await page.viewport(900, 740);
  const fake = household();
  fake.days = ["10", "11", "12"].map((day) =>
    occurrence("Walk", `2027-05-${day}T09:00:00`, `2027-05-${day}T09:30:00`, {
      repeats: true,
      recurrence_id: `2027-05-${day}`,
    }),
  );
  const view = await follow(fake, "week", "2027-05-11");
  expect(marked(view)[0]?.dataset["event"]).toBe(
    `stube:calendar:event:${id} 2027-05-11`,
  );
});

test("a link to an event behind +n opens it", async () => {
  await page.viewport(900, 740);
  const fake = household();
  fake.days = Array.from({ length: 10 }, (_, n) =>
    occurrence(
      `Lesson ${String(n)}`,
      "2027-05-11T09:00:00",
      "2027-05-11T10:00:00",
      {
        id:
          "stube:calendar:event:" +
          (n === 9 ? id : other.slice(0, -1) + String(n)),
      },
    ),
  );
  const moment = (time: string) => ({
    date_time: `2027-05-11T${time}:00`,
    time_zone: "UTC",
  });
  fake.event = () =>
    Response.json({
      etag: '"now"',
      has_reminder: false,
      event: {
        title: "Lesson 9",
        start: moment("09:00"),
        end: moment("10:00"),
        repeat: null,
        location: null,
        notes: null,
      },
    });
  fake.last = "week";
  const view = fake.open("en-GB", `/event/${id}?day=2027-05-11`);
  await view.findByRole("article", { name: "Lesson 9" });
  expect(view.queryByRole("dialog")).toBeNull();
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
  expect(await view.findByRole("region", { name: "Hours" })).toBeTruthy();
});

test("a link scrolls to an event above what was in view", async () => {
  await page.viewport(900, 740);
  const fake = household();
  fake.days = [
    occurrence("Night bus", "2027-05-11T02:00:00", "2027-05-11T02:30:00"),
    occurrence("Pickup", "2027-05-11T20:00:00", "2027-05-11T20:30:00", {
      id: "stube:calendar:event:" + other,
    }),
  ];
  fake.last = "day";
  const view = fake.open("en-GB", `/event/${other}?day=2027-05-11`);
  await arrived(view, "Pickup");
  fake.ctx.navigate(`/event/${id}?day=2027-05-11`);
  await arrived(view, "Night bus");
  inView(view);
});

test("a link to a long event shows its start", async () => {
  await page.viewport(900, 740);
  const fake = household();
  fake.days = [
    occurrence("Course", "2027-05-11T03:00:00", "2027-05-11T22:00:00"),
  ];
  const view = await follow(fake, "week", "2027-05-11");
  const hours = view.getByRole("region", { name: "Hours" });
  const top = marked(view)[0]?.getBoundingClientRect().top ?? 0;
  const above = hours.querySelector(".above")?.getBoundingClientRect();
  expect(top).toBeGreaterThanOrEqual((above?.bottom ?? 0) - 1);
  expect(top).toBeLessThan(hours.getBoundingClientRect().bottom - 48);
});

test("a link to an event that they can only see opens it to read", async () => {
  await page.viewport(900, 740);
  const fake = household();
  const club = "stube:calendar:added:" + other;
  fake.calendars.push(
    place(club, "added", "Club", "red", {
      owner: "stube:core:account:" + third,
      seen_by: "people",
      can_change: false,
    }),
  );
  fake.days = [
    occurrence("Chess", "2027-05-11T19:00:00", "2027-05-11T21:00:00", {
      calendar: club,
    }),
  ];
  fake.event = () =>
    Response.json({
      etag: '"now"',
      has_reminder: false,
      event: {
        title: "Chess",
        start: { date_time: "2027-05-11T19:00:00", time_zone: "UTC" },
        end: { date_time: "2027-05-11T21:00:00", time_zone: "UTC" },
        repeat: null,
        location: "Library",
        notes: null,
      },
    });
  const view = await follow(fake, "week", "2027-05-11");
  marked(view)[0]?.click();
  await view.findByRole("article", { name: "Chess" });
  expect(view.getByText("Library")).toBeTruthy();
  expect(view.queryByRole("textbox")).toBeNull();
  expect(view.queryByRole("button", { name: /Save|Delete|Move/ })).toBeNull();
});
