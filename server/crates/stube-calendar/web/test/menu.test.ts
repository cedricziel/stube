import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { pressAndHold } from "../../../../../web/packages/ui/test/browser/touch.ts";
import type { Occurrence } from "../src/month.ts";
import {
  calendar,
  club,
  events,
  Fake,
  id,
  occurrence,
  own,
  place,
} from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const EVENT = `${events}/${id}`;
const DAY = "2027-03-17T08:00:00Z";
const dentist = () =>
  occurrence("Dentist", "2027-03-17T09:00:00", "2027-03-17T09:30:00", {
    calendar: own,
  });
const pickup = (more: Partial<Occurrence> = {}) =>
  occurrence("Pickup", "2027-03-17T09:00:00", "2027-03-17T09:30:00", {
    repeats: true,
    recurrence_id: DAY,
    ...more,
  });

async function start(row: Occurrence, status = 204, changes = true) {
  const fake = new Fake();
  fake.days = [row];
  if (!changes)
    fake.calendars = fake.calendars.map((one) => ({
      ...one,
      can_change: false,
    }));
  fake.calendars.push(place(club, "added", "Club", "green"));
  fake.event = (_, init) => {
    if (!init?.method)
      return Response.json({
        etag: '"now"',
        ical: "",
        event: null,
        has_reminder: false,
      });
    if (status !== 204) return Fake.problem(status, "Refused");
    if (init.method === "DELETE") fake.days = [];
    return new Response(null, { status });
  };
  const view = fake.open();
  const button = await view.findByRole("button", { name: row.title });
  return { fake, view, button };
}

const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const entries = () => [
  ...(menu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
];
const offered = () =>
  entries().map((item) => item.textContent.replace(/\s+/g, " ").trim());
async function choose(name: string) {
  const found = entries().find((item) =>
    item.textContent.trim().startsWith(name),
  );
  if (!found) throw new Error(`${name} is not offered`);
  await userEvent.click(found);
}
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });
const named = () => menu()?.getAttribute("aria-label");
const day = (date: string) => {
  const found = document.querySelector(`[data-day="${date}"]`);
  if (!found) throw new Error(`no ${date}`);
  return found;
};
const CHOSEN = () =>
  document
    .querySelector('[role=gridcell][aria-selected="true"]')
    ?.getAttribute("data-day");

test("an event offers what its form can do and gives the focus back", async () => {
  const { view, button } = await start(dentist());

  await rightClick(button);

  expect(named()).toBe("Actions for Dentist");
  expect(offered()).toEqual([
    "Open Enter",
    "Move to Household",
    "Move to Club",
    "Delete event",
  ]);
  expect(await axeViolations(view.container)).toEqual([]);
  await userEvent.keyboard("{Escape}");
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(button);
});

test("the menu key opens the same menu", async () => {
  const { button } = await start(dentist());
  button.focus();

  await userEvent.keyboard("{Shift>}{F10}{/Shift}");

  expect(named()).toBe("Actions for Dentist");
});

test("press and hold opens the menu and not the event", async () => {
  const { view, button } = await start(dentist());

  await pressAndHold(button);

  expect(named()).toBe("Actions for Dentist");
  expect(view.queryByRole("form")).toBeNull();
});

test("deletes an event after the question", async () => {
  const { fake, view, button } = await start(dentist());
  await rightClick(button);
  await choose("Delete event");

  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("Delete “Dentist”?");
  expect(fake.sent).toEqual([]);
  await userEvent.click(view.getByRole("button", { name: "Delete event" }));

  await waitFor(() => {
    expect(view.queryByRole("button", { name: "Dentist" })).toBeNull();
  });
  expect(fake.sent.map(({ path, init }) => [init.method, path])).toEqual([
    ["DELETE", EVENT],
  ]);
  expect(new Headers(fake.sent[0]?.init.headers).get("if-match")).toBe('"now"');
});

test("moves an event to the calendar that was named", async () => {
  const { fake, view, button } = await start(dentist());
  await rightClick(button);
  await choose("Move to Household");
  await view.findByRole("dialog");
  await userEvent.click(
    view.getByRole("button", { name: "Move to Household" }),
  );

  await waitFor(() => {
    expect(fake.sent.map(({ path }) => path)).toEqual([`${EVENT}/move`]);
  });
  expect(fake.bodies).toEqual([{ calendar }]);
});

test("a repeating event says whether it is about one day or all", async () => {
  const { fake, view, button } = await start(pickup());

  await rightClick(button);
  expect(offered()).toEqual([
    "Open this day",
    "Open this and all following days",
    "Open all days",
    "Move all days to Private",
    "Move all days to Club",
    "Delete this day",
    "Delete this and all following days",
    "Delete all days",
  ]);
  await choose("Delete this day");
  expect((await view.findByRole("dialog")).textContent).toContain(
    "The other days stay",
  );
  await userEvent.click(view.getByRole("button", { name: "Delete this day" }));

  await waitFor(() => {
    expect(fake.sent.map(({ path }) => path)).toEqual([
      `${EVENT}?recurrence_id=${encodeURIComponent(DAY)}`,
    ]);
  });
});

test("offers the following days, but not on the first day", async () => {
  const { fake, view, button } = await start(pickup({ first: true }));
  await rightClick(button);
  expect(offered().join()).not.toContain("following");
  await userEvent.keyboard("{Escape}");
  // Nor to someone who can only see it.
  cleanup();
  const seen = await start(pickup(), 204, false);
  await rightClick(seen.button);
  expect(offered()).toEqual(["Open this day", "Open all days"]);
  expect([...fake.sent, ...seen.fake.sent]).toEqual([]);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("deletes this and all following days after a question that names the day", async () => {
  const { fake, view, button } = await start(pickup());
  await rightClick(button);
  await choose("Delete this and all following days");
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toMatch(/^Delete “.*” from .* 2027 on\?/);
  expect(dialog.textContent).toContain("The days before it stay.");
  expect(dialog.textContent).toContain("It cannot be undone.");
  expect(fake.sent).toEqual([]);
  await userEvent.click(
    view.getByRole("button", { name: "Delete this and all following days" }),
  );
  await waitFor(() => {
    expect(fake.sent.map(({ init, path }) => [init.method, path])).toEqual([
      [
        "DELETE",
        `${EVENT}?recurrence_id=${encodeURIComponent(DAY)}&and_following=true`,
      ],
    ]);
  });
});

test("says when the server refuses, as the form does", async () => {
  const { view, button } = await start(dentist(), 403);
  await rightClick(button);
  await choose("Delete event");
  await view.findByRole("dialog");
  await userEvent.click(view.getByRole("button", { name: "Delete event" }));

  expect(await view.findByText("Refused")).toBeTruthy();
  expect(view.queryByRole("button", { name: "Dentist" })).toBeNull();
});

test("says that the event was changed meanwhile", async () => {
  const { view, button } = await start(dentist(), 412);
  await rightClick(button);
  await choose("Delete event");
  await view.findByRole("dialog");
  await userEvent.click(view.getByRole("button", { name: "Delete event" }));

  expect((await view.findByRole("alert")).textContent).toContain(
    "“Dentist” was changed meanwhile",
  );
});

test("an empty day starts an event there", async () => {
  const { view } = await start(dentist());

  await rightClick(day("2027-03-25"));
  // Browsers differ in the comma.
  expect(named()).toMatch(/^Actions for Thursday,? 25 March 2027$/);
  expect(offered()).toEqual(["New event here"]);
  await userEvent.keyboard("{Escape}");
  expect(CHOSEN()).toBe("2027-03-17");
  expect(day("2027-03-25").contains(document.activeElement)).toBe(true);
  await rightClick(day("2027-03-25"));
  await choose("New event here");

  await view.findByRole("form", { name: "New event" });
  const starts =
    view.container.querySelector<HTMLInputElement>("input[type=date]");
  expect(starts?.value).toBe("2027-03-25");
});

test("an event in the month opens its own menu", async () => {
  await start(dentist());
  const title = day("2027-03-17").querySelector("[data-title]");
  if (!title) throw new Error("no title");
  const cell = day("2027-03-17").getBoundingClientRect();
  const box = title.getBoundingClientRect();

  await userEvent.click(day("2027-03-17"), {
    button: "right",
    position: { x: box.x + 10 - cell.x, y: box.y + box.height / 2 - cell.y },
  });

  expect(named()).toBe("Actions for Dentist");
});

test("a person without a calendar keeps the menu of the system", async () => {
  const fake = new Fake();
  fake.calendars = [];
  fake.open();
  await waitFor(() => {
    expect(document.querySelector(".view")?.getAttribute("aria-busy")).toBe(
      "false",
    );
  });
  let kept = false;
  const see = (event: Event) => {
    kept = !event.defaultPrevented;
    event.preventDefault();
  };
  window.addEventListener("contextmenu", see);
  await rightClick(day("2027-03-25"));
  window.removeEventListener("contextmenu", see);

  expect(menu()).toBeNull();
  expect(kept).toBe(true);
});

test("a calendar offers what its button does, and nothing more for one of the household", async () => {
  const { view } = await start(dentist());

  await rightClick(view.getByText("Club"));
  expect(named()).toBe("Actions for Club");
  expect(offered()).toEqual([
    "Share calendar",
    "Rename or change colour",
    "Recently deleted",
    "Save as a file",
    "Delete calendar",
  ]);
  await userEvent.keyboard("{Escape}");
  await rightClick(view.getByText("Household"));
  expect(offered()).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
  ]);
  await userEvent.keyboard("{Escape}");

  await rightClick(view.getByText("Club"));
  await choose("Delete calendar");
  expect((await view.findByRole("dialog")).textContent).toContain(
    "Delete “Club”?",
  );
});

test("the menu key opens the menu of a calendar", async () => {
  const { view } = await start(dentist());
  const box = view.getByRole("checkbox", { name: "Household" });
  box.focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(named()).toBe("Actions for Household");
  expect(offered()).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
  ]);
});

/** The same page, with the hours of a day or a week. */
async function hours(rows: Occurrence[], as: "Day" | "Week") {
  const fake = new Fake();
  fake.days = rows;
  fake.event = (_, init) => {
    if (!init?.method)
      return Response.json({
        etag: '"now"',
        ical: "",
        event: null,
        has_reminder: false,
      });
    fake.days = fake.days.slice(1);
    return new Response(null, { status: 204 });
  };
  const view = fake.open();
  await fireEvent.click(view.getByRole("radio", { name: as }));
  await view.findByRole("region", { name: "Hours" });
  await view.findAllByRole("listitem");
  return { fake, view };
}
/** Right-clicks a day at a time, such as 13.75 for a quarter to two. */
async function pointAt(date: string, hour: number) {
  const column = document.querySelector<HTMLElement>(`[data-hours="${date}"]`);
  if (!column) throw new Error(`no hours of ${date}`);
  const { height, width } = column.getBoundingClientRect();
  await userEvent.click(column, {
    button: "right",
    position: { x: width - 4, y: (height * hour) / 24 },
  });
}

test.each(["Day", "Week"] as const)(
  "an event among the hours of a %s has the menu it has in the month",
  async (as) => {
    const { view } = await hours([dentist()], as);
    const event = await view.findByRole("button", { name: /^Dentist/ });

    await rightClick(event);

    expect(named()).toBe("Actions for Dentist");
    expect(offered()).toEqual([
      "Open Enter",
      "Move to Household",
      "Delete event",
    ]);
    await userEvent.keyboard("{Escape}");
    expect(document.activeElement).toBe(event);
  },
);

test.each(["Day", "Week"] as const)(
  "an empty time of a %s starts an event at that time",
  async (as) => {
    const { view } = await hours([dentist()], as);

    await pointAt("2027-03-17", 13.75);
    expect(named()).toMatch(/^Actions for Wednesday,? 17 March 2027, 13:30$/);
    expect(offered()).toEqual(["New event here"]);
    await userEvent.keyboard("{Escape}");
    expect(document.activeElement).toBe(
      view.getByRole("region", { name: "Hours" }),
    );
    await pointAt("2027-03-17", 13.75);
    await choose("New event here");

    await view.findByRole("form", { name: "New event" });
    const values = (type: string) =>
      [
        ...view.container.querySelectorAll<HTMLInputElement>(
          `input[type=${type}]`,
        ),
      ].map((input) => input.value);
    expect(values("date").slice(0, 2)).toEqual(["2027-03-17", "2027-03-17"]);
    expect(values("time").slice(0, 2)).toEqual(["13:30", "14:30"]);
  },
);

test("the name of a day in a week has the menu of the day", async () => {
  await hours([dentist()], "Week");
  const head = document.querySelector<HTMLElement>('[data-day="2027-03-19"]');
  if (!head) throw new Error("no Friday");

  await rightClick(head);

  expect(named()).toMatch(/^Actions for Friday,? 19 March 2027$/);
  expect(offered()).toEqual(["New event here"]);
  await userEvent.keyboard("{Escape}");
  expect(document.activeElement).toBe(head);
});

test("an event that goes on is one event on each of its days", async () => {
  const fair = occurrence("Fair", "2027-03-16", "2027-03-19", {
    calendar: own,
  });
  const { view } = await hours([fair], "Week");
  const [, second] = await view.findAllByRole("button", { name: /^Fair/ });
  if (!second) throw new Error("no second day");

  await rightClick(second);

  expect(named()).toBe("Actions for Fair");
  await userEvent.keyboard("{Escape}");
  expect(document.activeElement).toBe(second);
});

test("an event in the list of a full day has its menu, which works above the list", async () => {
  const rows = ["One", "Two", "Three", "Four", "Five", "Six"].map((title, n) =>
    occurrence(title, "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      id: `stube:calendar:event:${String(n)}`,
      calendar: own,
    }),
  );
  const { fake, view } = await hours(rows, "Week");
  await userEvent.click(await view.findByRole("button", { name: /more on/ }));
  const list = await view.findByRole("dialog");

  await rightClick(within(list).getByRole("button", { name: "One" }));
  expect(named()).toBe("Actions for One");
  await choose("Delete event");
  await view.findByText("Delete “One”?");
  await userEvent.click(view.getByRole("button", { name: "Delete event" }));

  await waitFor(() => {
    expect(within(list).queryByRole("button", { name: "One" })).toBeNull();
  });
  expect(within(list).getByRole("button", { name: "Two" })).toBeTruthy();
  expect(fake.sent.map(({ init }) => init.method)).toEqual(["DELETE"]);
});
