import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import {
  calendar,
  events,
  Fake,
  id,
  newEvent,
  occurrence,
  own,
} from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(() => {
  cleanup();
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
  fake.calendars = [{ id: own, kind: "private" }];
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
  const box = (name: string) => view.getByRole("checkbox", { name });
  await fireEvent.click(box("Private"));
  expect(view.queryByText("Clinic")).toBeNull();
  expect(today("1 event")).toBeTruthy();
  await fireEvent.click(box("Household"));
  expect(today("no events")).toBeTruthy();
  expect(view.getByText("No events in the calendars you show")).toBeTruthy();
  await fireEvent.click(box("Private"));
  expect(view.getByRole("button", { name: "Clinic" })).toBeTruthy();
  expect(view.queryByRole("button", { name: "Choir" })).toBeNull();
  expect(fake.asked).toHaveLength(1);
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
async function openEvent(from: string, ...answers: number[]) {
  const fake = new Fake();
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
