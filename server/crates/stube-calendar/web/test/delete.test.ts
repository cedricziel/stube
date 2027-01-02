import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { calendar, edit, events, Fake, id, occurrence } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-21T12:00:00") });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const recurrence = "2027-03-21T08:00:00Z";
const moment = (time: string) => ({
  date_time: `2027-03-21T${time}:00`,
  time_zone: "Europe/Berlin",
});

/** Answers each deletion with the next status; 0 loses the connection. */
async function open(which: "All days" | "Only this day", ...answers: number[]) {
  const fake = new Fake();
  fake.days = [
    occurrence(
      "Practice pickup",
      "2027-03-21T09:00:00",
      "2027-03-21T09:30:00",
      { repeats: true, recurrence_id: recurrence },
    ),
  ];
  fake.event = (_, init) => {
    if (!init?.method)
      return Response.json({
        etag: '"current"',
        ical: "",
        event: {
          calendar,
          title: "Practice pickup",
          start: moment("09:00"),
          end: moment("09:30"),
          repeat: null,
          location: null,
          notes: null,
        },
        has_reminder: false,
      });
    const status = answers.shift() ?? 204;
    if (!status) throw new Error("Lost connection");
    if (status !== 204) return Fake.problem(status, "Refused");
    fake.days = [];
    return new Response(null, { status });
  };
  const view = fake.open();
  const button = which === "All days" ? "Delete event" : "Delete this day";
  await fireEvent.click(
    await view.findByRole("button", { name: "Practice pickup" }),
  );
  await edit(view);
  await fireEvent.click(await view.findByRole("button", { name: which }));
  await view.findByRole("form");
  const ask = () => fireEvent.click(view.getByRole("button", { name: button }));
  await ask();
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain(
    which === "All days" ? "all its days" : "The other days stay",
  );
  const dialogNow = () => view.getByRole("dialog");
  const confirm = () =>
    fireEvent.click(within(dialogNow()).getByRole("button", { name: button }));
  const shown = () => view.queryByText("Practice pickup") !== null;
  return { view, fake, ask, confirm, shown };
}

test("asks before deleting and keeps the event on failure", async () => {
  const { view, fake, ask, confirm, shown } = await open("All days", 0, 204);
  await fireEvent.click(
    within(view.getByRole("dialog")).getByRole("button", { name: "Cancel" }),
  );
  expect(fake.sent).toHaveLength(0);
  expect(shown()).toBe(true);

  await ask();
  await confirm();
  await view.findByText(/not known whether it was deleted/);
  expect(shown()).toBe(true);

  await confirm();
  await view.findByText("No events on this day");
  expect(shown()).toBe(false);
  expect(fake.sent).toHaveLength(2);
  const [first, second] = fake.sent.map(({ path, init }) => {
    expect(path).toBe(events + "/" + id);
    return new Headers(init.headers);
  });
  expect(first?.get("If-Match")).toBe('"current"');
  expect(first?.get("Idempotency-Key")).toBeTruthy();
  expect(second?.get("Idempotency-Key")).toBe(first?.get("Idempotency-Key"));
});

test("deletes one day only", async () => {
  const { view, fake, confirm } = await open("Only this day");
  await confirm();
  await view.findByText("No events on this day");
  expect(fake.sent[0]?.path).toBe(
    `${events}/${id}?recurrence_id=${encodeURIComponent(recurrence)}`,
  );
  // The event is gone, so the day it was on has the focus.
  await waitFor(() => {
    expect(document.activeElement?.getAttribute("aria-label")).toContain(
      "21 March 2027",
    );
  });
});

test("keeps an event that someone changed in the meantime", async () => {
  const { view, confirm, shown } = await open("All days", 412);
  await confirm();
  await view.findByText(
    /changed this event in the meantime.*nothing was deleted/s,
  );
  expect(shown()).toBe(true);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("denied deletion clears the calendar", async () => {
  const { view, confirm, shown } = await open("All days", 403);
  await confirm();
  await view.findByText("Refused");
  expect(shown()).toBe(false);
});

test("says that a deleted event can come back for 30 days", async () => {
  const { view } = await open("All days");
  expect(view.getByRole("dialog").textContent).toContain(
    "It can be brought back for 30 days.",
  );
  const english = "It can be brought back for 30 days.";
  const german = "Der Termin lässt sich 30 Tage lang zurückholen.";
  const languages = [
    [en.deleteEvent, english],
    [de.deleteEvent, german],
    [deFormal.deleteEvent, german],
  ] as const;
  for (const [said, sentence] of languages) {
    for (const repeats of [true, false]) {
      for (const who of ["you", "people", "household"] as const) {
        expect(said.all(repeats, who)).toContain(sentence);
      }
    }
    for (const who of ["you", "people", "household"] as const) {
      expect(said.one(who)).not.toContain(sentence);
      expect(said.following(who)).not.toContain(sentence);
    }
  }
  cleanup();
  const { view: day } = await open("Only this day");
  expect(day.getByRole("dialog").textContent).not.toContain(
    "It can be brought back for 30 days.",
  );
});
