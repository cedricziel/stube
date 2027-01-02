import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Fields } from "../src/form.ts";
import { inWords } from "../src/reminders.ts";
import {
  calendar,
  edit,
  Fake,
  id,
  newEvent,
  occurrence,
  own,
  toCalendar,
} from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  document.documentElement.style.fontSize = "";
  await page.viewport(360, 740);
});

const recurrence = "2027-03-17T18:30:00Z";
const timed = {
  start: { date_time: "2027-03-17T19:30:00", time_zone: "Europe/Berlin" },
  end: { date_time: "2027-03-17T21:00:00", time_zone: "Europe/Berlin" },
};
const wholeDay = { start: { date: "2027-03-17" }, end: { date: "2027-03-18" } };
const choir: Fields = {
  calendar: own,
  title: "Choir",
  ...timed,
  repeat: null,
  location: null,
  notes: null,
};
const at = (id: number, minutes: number | null = null) => ({
  id,
  minutes_before_start: minutes,
});

/** The form of Choir, or of a new event without `stored`. */
async function open(
  stored?: Partial<Fields>,
  { days = 0, choose = "" }: { days?: number; choose?: string } = {},
) {
  const fake = new Fake();
  const event = { ...choir, ...stored };
  const repeats = event.repeat !== null;
  fake.days = [
    occurrence("Choir", "2027-03-17T19:30:00", "2027-03-17T21:00:00", {
      calendar: event.calendar,
      repeats,
      recurrence_id: repeats ? recurrence : null,
    }),
  ];
  fake.event = (_, init) =>
    init?.method
      ? Response.json({ id, etag: '"two"', event })
      : Response.json({
          etag: '"one"',
          ical: "BEGIN:VEVENT\r\nRECURRENCE-ID:20270317T183000Z\r\n".repeat(
            days,
          ),
          event,
          has_reminder: !!event.reminders?.length,
        });
  const view = fake.open();
  const press = (name: string) =>
    fireEvent.click(view.getByRole("button", { name }));
  if (stored) {
    await fireEvent.click(await view.findByRole("button", { name: "Choir" }));
    await edit(view);
    if (choose) {
      await view.findByRole("dialog");
      await press(choose);
    }
    await view.findByRole("form", { name: "Choir" });
  } else await newEvent(view);
  const field = (name = "Reminder") => view.getByRole("combobox", { name });
  const shown = (name?: string) => field(name).textContent.trim();
  const pick = async (label: string, name?: string) => {
    await fireEvent.click(field(name));
    await fireEvent.click(view.getByRole("option", { name: label }));
  };
  const save = async () => {
    await press("Save");
    if (stored) await toCalendar(view);
    else await view.findByRole("grid");
    return fake.bodies[0];
  };
  const tick = () =>
    fireEvent.click(view.getByRole("checkbox", { name: "All day" }));
  return { fake, view, press, field, shown, pick, save, tick };
}

test("adds an event with a reminder", async () => {
  const { view, shown, field, pick, save } = await open();
  expect(shown()).toBe("No reminder");
  expect(view.queryByText(/^Rings on/)).toBeNull();
  await fireEvent.click(field());
  expect(
    view.getAllByRole("option").map((one) => one.textContent.trim()),
  ).toEqual([
    "No reminder",
    "At the start",
    "10 minutes before",
    "1 hour before",
    "1 day before",
  ]);
  await fireEvent.click(field());
  await pick("10 minutes before");
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Swimming" },
  });
  expect(await save()).toMatchObject({
    title: "Swimming",
    reminders: [{ minutes_before_start: 10 }],
  });
});

test("offers the morning for whole days", async () => {
  const { view, field, pick, save, tick } = await open();
  await tick();
  await fireEvent.click(field());
  expect(
    view.getAllByRole("option").map((one) => one.textContent.trim()),
  ).toEqual([
    "No reminder",
    "On the day at 09:00",
    "1 day before at 09:00",
    "1 week before at 09:00",
  ]);
  await fireEvent.click(field());
  await pick("1 day before at 09:00");
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Swimming" },
  });
  expect(await save()).toMatchObject({
    reminders: [{ minutes_before_start: 900 }],
  });
});

test("shows a reminder that fits no choice and leaves it alone", async () => {
  const { view, shown, save } = await open({ reminders: [at(0, 25)] });
  expect(shown()).toBe("25 minutes before");
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Late choir" },
  });
  expect(await save()).toEqual({ title: "Late choir" });
});

test("keeps a reminder of another app until it is removed", async () => {
  const { shown, pick, save } = await open({ reminders: [at(0), at(1, 10)] });
  expect(shown()).toBe("Set by another app");
  expect(shown("Reminder 2")).toBe("10 minutes before");
  await pick("1 hour before", "Reminder 2");
  await pick("No reminder");
  await pick("Set by another app");
  expect(await save()).toEqual({
    reminders: [{ id: 0 }, { id: 1, minutes_before_start: 60 }],
  });
});

test("replaces a reminder of another app by one that rings", async () => {
  const { pick, save } = await open({ reminders: [at(0), at(1, 10)] });
  await pick("1 hour before");
  expect(await save()).toEqual({
    reminders: [{ minutes_before_start: 60 }, { id: 1 }],
  });
});

test("adds and removes a second one", async () => {
  const { view, field, press, pick, save } = await open({
    reminders: [at(0, 10)],
  });
  await press("Add another reminder");
  await waitFor(() => {
    expect(document.activeElement).toBe(field("Reminder 2"));
  });
  // One that is empty has to be used first.
  expect(
    view.queryByRole("button", { name: "Add another reminder" }),
  ).toBeNull();
  await pick("10 minutes before", "Reminder 2");
  await press("Save");
  await view.findByText("There is already a reminder at this time.");
  expect(document.activeElement).toBe(field("Reminder 2"));
  expect(field().getAttribute("aria-invalid")).toBeNull();
  await pick("At the start", "Reminder 2");
  await pick("No reminder");
  expect(await save()).toEqual({ reminders: [{ minutes_before_start: 0 }] });
});

test("stops at five", async () => {
  const { view, press, pick } = await open({
    reminders: [at(0, 1), at(1, 2), at(2, 3), at(3, 4)],
  });
  await press("Add another reminder");
  await pick("At the start", "Reminder 5");
  expect(
    view.queryByRole("button", { name: "Add another reminder" }),
  ).toBeNull();
});

test("says who is reminded", async () => {
  const { view, pick } = await open();
  await pick("10 minutes before");
  const group = within(view.getByRole("group", { name: "Reminders" }));
  expect(
    group.getByText(
      "Rings on phones and computers that have this calendar. Stube itself does not ring.",
    ),
  ).toBeTruthy();
  cleanup();
  const others = await open({ calendar, reminders: [at(0, 10)] });
  expect(
    others.view.getByText(
      "Rings on phones and computers that have this calendar, for everyone who has it. Stube itself does not ring.",
    ),
  ).toBeTruthy();
});

test("whole day changes what the reminder means", async () => {
  const { shown, save, tick } = await open({ reminders: [at(0, 10)] });
  await tick();
  expect(shown()).toBe("1 day before at 23:50");
  expect(await save()).toEqual({ ...wholeDay });
});

test("whole day switched off asks for another time", async () => {
  const { fake, view, field, shown, press, pick, save, tick } = await open({
    ...wholeDay,
    reminders: [at(0, 900), at(1, -540)],
  });
  expect(shown("Reminder 2")).toBe("On the day at 09:00");
  await tick();
  expect(shown("Reminder 2")).toBe("9 hours after the start");
  await press("Save");
  await view.findByText(/^This is after the start\./);
  expect(document.activeElement).toBe(field("Reminder 2"));
  expect(fake.sent).toHaveLength(0);
  await pick("At the start", "Reminder 2");
  expect(await save()).toMatchObject({
    reminders: [{ id: 0 }, { id: 1, minutes_before_start: 0 }],
  });
});

test("a reminder after the start that a phone left does not stop a save", async () => {
  const { view, shown, save } = await open({ reminders: [at(0, -540)] });
  expect(shown()).toBe("9 hours after the start");
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Late choir" },
  });
  expect(await save()).toEqual({ title: "Late choir" });
});

test("a new title leaves whole days with a reminder after them alone", async () => {
  // The server gives no time for one after the first day.
  const { view, shown, save } = await open({
    ...wholeDay,
    reminders: [at(0), at(1, -2_000)],
  });
  expect(shown()).toBe("Set by another app");
  expect(shown("Reminder 2")).toBe("1 day after at 09:20");
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Late choir" },
  });
  expect(await save()).toEqual({ title: "Late choir" });
});

const weekly = {
  repeat: {
    frequency: "weekly" as const,
    interval: 1,
    weekdays: ["we" as const],
  },
  reminders: [at(0, 10)],
};

test("only this day has its own", async () => {
  const { view, pick, save } = await open(weekly, { choose: "Only this day" });
  await pick("1 hour before");
  expect(view.queryByText(/changed one by one|on its own/)).toBeNull();
  expect(await save()).toEqual({
    reminders: [{ id: 0, minutes_before_start: 60 }],
    recurrence_id: recurrence,
  });
});

test("says how many days keep their own reminders", async () => {
  const { view, pick, save } = await open(weekly, {
    choose: "All days",
    days: 2,
  });
  const words =
    "2 days were changed one by one. They keep their own reminders.";
  expect(view.queryByText(words)).toBeNull();
  await pick("No reminder");
  expect(view.getByText(words)).toBeTruthy();
  expect(await save()).toEqual({ reminders: [] });
});

test("the move says who will be reminded", async () => {
  const { view, press } = await open({ reminders: [at(0, 10)] });
  await press("Move to Household");
  const question = await view.findByRole("dialog", { name: /^Move/ });
  expect(question.textContent).toContain(
    "Its reminder will ring for them too.",
  );
  cleanup();
  const back = await open({ calendar, reminders: [at(0, 10)] });
  await back.press("Move to Private");
  const other = await back.view.findByRole("dialog", { name: /^Move/ });
  expect(other.textContent).not.toContain("reminder");
});

test("reminders fit a narrow window and large text", async () => {
  await page.viewport(320, 740);
  document.documentElement.style.fontSize = "200%";
  const { view, press, field } = await open({
    calendar,
    reminders: [at(0, -540), at(1), at(2, 10_081)],
  });
  await press("Add another reminder");
  await fireEvent.keyDown(field("Reminder 4"), { key: "ArrowDown" });
  await fireEvent.keyDown(field("Reminder 4"), { key: "ArrowDown" });
  await fireEvent.keyDown(field("Reminder 4"), { key: "Enter" });
  expect(field("Reminder 4").textContent.trim()).toBe("At the start");
  // The line with Save covers the padding of the page.
  const section = view.container.querySelector("section");
  expect(section?.scrollWidth).toBe(section?.clientWidth);
  expect(await axeViolations(view.container)).toEqual([]);
});

/** A keyboard alone, with the real keys and the real focus of the browser. */
test("sets, changes and removes reminders with a keyboard alone", async () => {
  const { view, field, shown, save } = await open({ reminders: [at(0, 10)] });
  const focused = () => document.activeElement;
  const another = () =>
    view.queryByRole("button", { name: "Add another reminder" });
  field().focus();

  // Add: the new line takes the focus, and there is no second empty one to add.
  await userEvent.keyboard("{Tab}");
  expect(focused()).toBe(another());
  await userEvent.keyboard("{Enter}");
  await waitFor(() => {
    expect(focused()).toBe(field("Reminder 2"));
  });
  expect(another()).toBeNull();
  await userEvent.keyboard("{Enter}{End}{Enter}");
  expect(shown("Reminder 2")).toBe("1 day before");
  expect(focused()).toBe(field("Reminder 2"));

  // Change the time of the first. Escape leaves the list, not the form.
  await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
  expect(focused()).toBe(field());
  await userEvent.keyboard("{Enter}{ArrowDown}{Escape}");
  expect(shown()).toBe("10 minutes before");
  expect(field().getAttribute("aria-expanded")).toBe("false");
  expect(view.getByRole("form", { name: "Choir" })).toBeTruthy();
  await userEvent.keyboard("{Enter}{ArrowDown}{Enter}");
  expect(shown()).toBe("1 hour before");

  // Remove it: its line stays for another choice, and so does the focus.
  await userEvent.keyboard("{Enter}{Home}{Enter}");
  expect(shown()).toBe("No reminder");
  expect(focused()).toBe(field());
  expect(another()).toBeNull();
  await userEvent.keyboard("{Tab}");
  expect(focused()).toBe(field("Reminder 2"));
  // The next one is the field after the reminders, not the page.
  await userEvent.keyboard("{Tab}");
  expect(focused()).toBe(view.getByLabelText("Place"));

  expect(await save()).toMatchObject({
    reminders: [{ minutes_before_start: 1_440 }],
  });
});

test("says when a reminder rings", () => {
  const timed = [0, 1, 90, 120, 2_880, 10_080, -60];
  expect(timed.map((one) => inWords(one, false, "en-GB"))).toEqual([
    "At the start",
    "1 minute before",
    "90 minutes before",
    "2 hours before",
    "2 days before",
    "1 week before",
    "1 hour after the start",
  ]);
  const wholeDays = [0, 1_440, -1_439, 1_441, -1_440, -2_000, -3_000];
  expect(wholeDays.map((one) => inWords(one, true, "en-GB"))).toEqual([
    "On the day at 00:00",
    "1 day before at 00:00",
    "On the day at 23:59",
    "2 days before at 23:59",
    "1 day after at 00:00",
    "1 day after at 09:20",
    "2 days after at 02:00",
  ]);
});
