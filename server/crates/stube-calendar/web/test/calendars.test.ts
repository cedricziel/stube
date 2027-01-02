import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Calendar } from "../src/api.ts";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import {
  action,
  calendar,
  club,
  edit,
  events,
  Fake,
  id,
  newEvent,
  occurrence,
  own,
  place,
  toCalendar,
} from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1100, 800);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
  vi.useRealTimers();
});

const EVERYONE =
  "Everyone in your household except guests can see and change this event.";
const ONLY_YOU = "Only you see this event in Stube.";
const SERVER = "Whoever runs the server can reach the stored data.";

async function openForm(fake = new Fake()) {
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  const view = fake.open();
  const start = () => newEvent(view);
  const form = await start();
  const save = async () => {
    await fireEvent.input(view.getByLabelText("Title"), {
      target: { value: "Clinic" },
    });
    await fireEvent.click(view.getByRole("button", { name: "Save" }));
    await view.findByRole("grid");
  };
  return { fake, view, form, start, save };
}

test("starts in Private and names the audience", async () => {
  const { fake, view, form, start, save } = await openForm();
  const radio = (name: string) =>
    view.getByRole("radio", { name }) as HTMLInputElement;
  expect(view.getByRole("radiogroup", { name: "Calendar" })).toBeTruthy();
  expect(radio("Private").checked).toBe(true);
  expect(form.textContent).toContain(ONLY_YOU);
  expect(form.textContent).toContain(SERVER);
  expect(await axeViolations(view.container)).toEqual([]);
  await save();

  await start();
  // The choice from before is not remembered.
  expect(radio("Private").checked).toBe(true);
  await fireEvent.click(radio("Household"));
  expect(view.getByRole("form").textContent).toContain(EVERYONE);
  expect(view.getByRole("form").textContent).not.toContain(ONLY_YOU);
  await save();
  expect(fake.bodies.map((body) => body["calendar"])).toEqual([own, calendar]);
});

test("a guest has only Private and nothing to choose", async () => {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal")];
  const { view, form, save } = await openForm(fake);
  expect(view.queryByRole("radiogroup")).toBeNull();
  expect(form.textContent).toContain(ONLY_YOU);
  await save();
  expect(fake.bodies[0]?.["calendar"]).toBe(own);
  expect(view.queryByRole("checkbox")).toBeNull();
});

test("shows or hides each calendar", async () => {
  const fake = new Fake();
  fake.days = [
    occurrence("Clinic", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      calendar: own,
    }),
    occurrence("Choir", "2027-03-17T19:00:00", "2027-03-17T21:00:00", {
      id: "stube:calendar:event:other",
    }),
  ];
  const view = fake.open();
  const clinic = await view.findByRole("button", { name: "Clinic" });
  expect(clinic.closest("li")?.textContent).toContain("Private");
  const today = (count: string) =>
    view.getByRole("button", {
      name: new RegExp(`17 March 2027, today, ${count}`),
    });
  expect(today("2 events")).toBeTruthy();
  // Hiding is at once and loads nothing.
  const box = (name: string) => view.getByRole("checkbox", { name });
  await fireEvent.click(box("Private"));
  expect(view.queryByText("Clinic")).toBeNull();
  expect(today("1 event")).toBeTruthy();
  await fireEvent.click(box("Household"));
  expect(today("no events")).toBeTruthy();
  expect(view.getByText("No events in the calendars you show")).toBeTruthy();
  expect(fake.asked).toHaveLength(1);
  await fireEvent.click(box("Private"));
  expect(await view.findByRole("button", { name: "Clinic" })).toBeTruthy();
  expect(view.queryByRole("button", { name: "Choir" })).toBeNull();
  expect(await axeViolations(view.container)).toEqual([]);

  // A new event is never hidden from the person who made it.
  fake.event = () => Response.json({ etag: '"new"' }, { status: 201 });
  await newEvent(view);
  await fireEvent.click(await view.findByRole("radio", { name: "Household" }));
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Match" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  expect(await view.findByRole("button", { name: "Choir" })).toBeTruthy();
});

const moment = (time: string) => ({
  date_time: `2027-03-17T${time}:00`,
  time_zone: "Europe/Berlin",
});

/** Opens an event in `from`. Answers each move with the next status; 0 loses it. */
async function openEvent(from: string, ...[first, ...rest]: (number | Fake)[]) {
  const fake = first instanceof Fake ? first : new Fake();
  const answers = [first, ...rest].filter((one) => typeof one === "number");
  const row = (more: object) =>
    occurrence("Clinic", "2027-03-17T09:00:00", "2027-03-17T10:00:00", more);
  fake.days = [row({ calendar: from })];
  let there = true;
  fake.event = (_, init) => {
    if (!init?.method)
      return there
        ? Response.json({
            etag: '"current"',
            ical: "",
            event: {
              calendar: from,
              title: "Clinic",
              start: moment("09:00"),
              end: moment("10:00"),
              repeat: null,
              location: null,
              notes: null,
            },
            has_reminder: false,
          })
        : undefined;
    const status = answers.shift() ?? 200;
    if (!status) throw new Error("Lost connection");
    if (status === 410) {
      there = false;
      return Fake.problem(404, "Not found");
    }
    if (status !== 200) return Fake.problem(status, "Refused");
    const to = from === own ? calendar : own;
    const moved = { id: "stube:calendar:event:moved", calendar: to };
    fake.days = [row(moved)];
    return Response.json({ ...moved, etag: '"new"' });
  };
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Clinic" }));
  await edit(view);
  const form = await view.findByRole("form", { name: "Clinic" });
  const to = from === own ? "Household" : "Private";
  const ask = async () => {
    await fireEvent.click(view.getByRole("button", { name: `Move to ${to}` }));
    return view.findByRole("dialog");
  };
  const confirm = () =>
    fireEvent.click(
      within(view.getByRole("dialog")).getByRole("button", {
        name: `Move to ${to}`,
      }),
    );
  return { fake, view, form, ask, confirm };
}

test.each([
  {
    from: own,
    to: calendar,
    now: ONLY_YOU,
    says: "Everyone in your household except guests will see and can change this.",
  },
  {
    from: calendar,
    to: own,
    now: EVERYONE,
    says: "The others will no longer see it. Copies on their phones go away at the next refresh.",
  },
])(
  "says who gains and who loses sight on a move from $from",
  async ({ from, to, now, says }) => {
    const { fake, view, form, ask, confirm } = await openEvent(from, 0, 200);
    expect(form.textContent).toContain(now);
    const dialog = await ask();
    expect(dialog.textContent).toContain(says);
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );
    expect(fake.sent).toHaveLength(0);

    await ask();
    expect(await axeViolations(view.container)).toEqual([]);
    await confirm();
    await view.findByText(/not known whether it was moved/);
    await confirm();
    await toCalendar(view);
    await waitFor(() => {
      const row = view.getByRole("button", { name: "Clinic" }).closest("li");
      expect(row?.textContent.includes("Private")).toBe(to === own);
    });
    expect(fake.sent).toHaveLength(2);
    expect(fake.sent[1]).toEqual(fake.sent[0]);
    expect(fake.sent[0]?.path).toBe(`${events}/${id}/move`);
    expect(fake.bodies[0]).toEqual({ calendar: to });
    const headers = new Headers(fake.sent[0]?.init.headers);
    expect(headers.get("If-Match")).toBe('"current"');
    expect(headers.get("Idempotency-Key")).toBeTruthy();
  },
);

test("moves only what is saved", async () => {
  const { view } = await openEvent(own);
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Clinic, second floor" },
  });
  const button = view.getByRole("button", { name: "Move to Household" });
  expect((button as HTMLButtonElement).disabled).toBe(true);
  expect(view.getByText("Save your changes before you move it.")).toBeTruthy();
});

test("a refused move says why and changes nothing", async () => {
  const { view, ask, confirm } = await openEvent(own, 409, 412, 404, 410);
  await ask();
  await confirm();
  await view.findByText(/Household already has this event/);
  await confirm();
  await view.findByText(
    /changed this event in the meantime.*nothing was moved/s,
  );
  expect(view.queryByRole("dialog")).toBeNull();
  await ask();
  await confirm();
  await view.findByText(
    "You cannot use Household any more, so nothing was moved.",
  );
  await ask();
  await confirm();
  await waitFor(() => {
    expect(view.queryByRole("form")).toBeNull();
  });
  await view.findByText(/is not in the calendar any more/);
});

test.each([
  { from: own, says: "here and on your phone" },
  { from: calendar, says: "for everyone in the household" },
])("a deletion says whom it is for: $says", async ({ from, says }) => {
  const { view } = await openEvent(from);
  await fireEvent.click(view.getByRole("button", { name: "Delete event" }));
  expect((await view.findByRole("dialog")).textContent).toContain(says);
});

/** A person with their own calendar "Club" beside the two that everyone has. */
function withClub(more: Calendar[] = []) {
  const fake = new Fake();
  fake.calendars = [
    place(calendar, "shared", "Household", "blue"),
    place(club, "added", "Club", "red"),
    ...more,
    place(own, "private", "Private", "teal"),
  ];
  return fake;
}

test("names who sees a calendar that is shared with chosen people", async () => {
  const some = ["stube:core:account:b", "stube:core:account:c"];
  const others = [
    place(id, "added", "Choir", "pink", { seen_by: "people", people: some }),
    place(id + "1", "added", "Trips", "grey", { seen_by: "household" }),
  ];
  const { view, form } = await openForm(withClub(others));
  const choose = async (name: string) => {
    await fireEvent.click(view.getByRole("combobox", { name: "Calendar" }));
    await fireEvent.click(await view.findByRole("option", { name }));
    return form.textContent;
  };
  expect(await choose("Choir")).toContain(
    "You and 2 other people can see this event.",
  );
  const said = await choose("Trips");
  expect(said).toContain(
    "Everyone in your household except guests can see this event.",
  );
  expect(said).not.toContain(ONLY_YOU);
});

test("says who would see an event that moves to a shared calendar", async () => {
  const fake = new Fake();
  fake.calendars.push(
    place(club, "added", "Club", "red", {
      seen_by: "people",
      people: ["stube:core:account:b"],
    }),
    place(id, "added", "School", "pink", { can_change: false }),
  );
  const { view } = await openEvent(own, fake);
  // Not School, which they can only see.
  await fireEvent.click(view.getByRole("button", { name: "Move to …" }));
  expect(view.queryByRole("menuitem", { name: "School" })).toBeNull();
  await fireEvent.click(view.getByRole("menuitem", { name: "Club" }));
  expect((await view.findByRole("dialog")).textContent).toContain(
    "You and 1 other person will see this.",
  );
});

test.each([
  {
    to: "Club",
    says: "You and 1 other person will see this. People who see it only in Household no longer see it. Copies on their phones go away at the next refresh.",
  },
  {
    to: "Trips",
    says: "Everyone in your household except guests will see this. People who can change it in Household may only see it there.",
  },
])("says what the others lose on a move to $to", async ({ to, says }) => {
  const fake = new Fake();
  fake.calendars.push(
    place(club, "added", "Club", "red", {
      seen_by: "people",
      people: ["stube:core:account:b"],
    }),
    place(id, "added", "Trips", "pink", { seen_by: "household" }),
  );
  const { view } = await openEvent(calendar, fake);
  await fireEvent.click(view.getByRole("button", { name: "Move to …" }));
  await fireEvent.click(view.getByRole("menuitem", { name: to }));
  expect((await view.findByRole("dialog")).textContent).toContain(says);
});

test("does not offer a calendar that they can only see", async () => {
  const { fake, view, form } = await openForm(
    withClub([
      place(id, "added", "School", "pink", {
        seen_by: "people",
        can_change: false,
      }),
    ]),
  );
  expect(form.textContent).toContain("Club");
  expect(form.textContent).not.toContain("School");
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  expect(await view.findByRole("checkbox", { name: "School" })).toBeTruthy();
  await action(view, "Import");
  await view.findByRole("radiogroup", { name: "Import into" });
  expect(view.queryByRole("radio", { name: "School" })).toBeNull();
  expect(fake.bodies).toEqual([]);
});

test("names the calendar of each event without colour", async () => {
  const fake = withClub();
  const day = (title: string, calendar: string) =>
    occurrence(title, "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      id: `stube:calendar:event:${title}`,
      calendar,
    });
  fake.days = [day("Match", club), day("Clinic", own), day("Choir", calendar)];
  const view = fake.open();
  const row = async (name: string) =>
    (await view.findByRole("button", { name })).closest("li");
  expect((await row("Match"))?.textContent).toContain("Club");
  expect((await row("Clinic"))?.textContent).toContain("Private");
  expect((await row("Choir"))?.textContent).toContain("Household");
  // Only Private has the lock, in the day and in the month.
  expect((await row("Clinic"))?.querySelectorAll("svg")).toHaveLength(2);
  expect((await row("Match"))?.querySelectorAll("svg")).toHaveLength(1);
  const cell = view.getByRole("button", { name: /17 March 2027/ });
  expect(cell.closest("td")?.querySelectorAll("svg")).toHaveLength(1);
  const mark = (await row("Match"))?.querySelector(".calendar");
  if (!mark) throw new Error("The row does not name its calendar");
  expect(getComputedStyle(mark).borderInlineStartColor).toBe(
    "rgb(176, 54, 28)",
  );
  expect(await axeViolations(view.container)).toEqual([]);

  await fireEvent.click(view.getByRole("checkbox", { name: "Club" }));
  expect(view.queryByRole("button", { name: "Match" })).toBeNull();
  expect(view.getByRole("button", { name: "Clinic" })).toBeTruthy();
});

test("offers every calendar in the form, the import and the move", async () => {
  const { fake, view, form, start, save } = await openForm(withClub());
  const names = () =>
    view.getAllByRole("radio").map((radio) => radio.parentElement?.innerText);
  expect(names()).toEqual(["Private", "Household", "Club"]);
  await fireEvent.click(view.getByRole("radio", { name: "Club" }));
  expect(form.textContent).toContain(ONLY_YOU);
  await save();
  expect(fake.bodies[0]?.["calendar"]).toBe(club);

  await action(view, "Import");
  await view.findByRole("radiogroup", { name: "Import into" });
  expect(names()).toEqual(["Private", "Household", "Club"]);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));

  // Many of them open as a list.
  fake.calendars.push(
    place(club + "a", "added", "Work", "grey"),
    place(club + "b", "added", "School", "pink"),
  );
  await action(view, "Refresh");
  await view.findByRole("checkbox", { name: "School" });
  await start();
  const chosen = view.getByRole("combobox", { name: "Calendar" });
  expect(chosen.textContent).toContain("Private");
  await fireEvent.click(chosen);
  await fireEvent.click(await view.findByRole("option", { name: "School" }));
  await save();
  expect(fake.bodies[1]?.["calendar"]).toBe(club + "b");
});

test("moves an event to the calendar that was chosen", async () => {
  const { fake, view } = await openEvent(own, withClub());
  await fireEvent.click(view.getByRole("button", { name: "Move to …" }));
  await fireEvent.click(await view.findByRole("menuitem", { name: "Club" }));
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("Only you see it there, as now.");
  expect(dialog.textContent).not.toContain("phone");
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Move to Club" }),
  );
  await toCalendar(view);
  expect(fake.bodies).toEqual([{ calendar: club }]);
});
