import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Fields } from "../src/form.ts";
import type { Occurrence } from "../src/month.ts";
import {
  calendar,
  edit,
  events,
  Fake,
  id,
  local,
  occurrence,
  toCalendar,
} from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const recurrence = "2027-03-17T18:30:00Z";
const at = (time: string, day = "2027-03-17") => ({
  date_time: `${day}T${time}:00`,
  time_zone: "Europe/Berlin",
});
const choir: Fields = {
  calendar,
  title: "Choir",
  start: at("19:30", "2027-03-03"),
  end: at("21:00", "2027-03-03"),
  repeat: { frequency: "weekly", interval: 1, weekdays: ["we"] },
  location: "Community hall",
  notes: null,
};
const day: Fields = {
  ...choir,
  start: at("19:30"),
  end: at("21:00"),
  repeat: null,
};

/** The series from that day on, without what is before it. */
const rest: Fields = { ...choir, start: at("19:30"), end: at("21:00") };
const FOLLOWING = "This and all following days";

const low = (text: string) => text.charAt(0).toLowerCase() + text.slice(1);

interface Setup {
  row?: Partial<Occurrence>;
  series?: Fields | null;
  reminder?: boolean;
  /** Answers changes in turn. 0 loses the connection. */
  answers?: (number | Response)[];
}

function open({
  row,
  series = choir,
  reminder = false,
  answers = [],
}: Setup = {}) {
  const fake = new Fake();
  fake.days = [
    occurrence("Choir", "2027-03-17T19:30:00", "2027-03-17T21:00:00", {
      repeats: true,
      recurrence_id: recurrence,
      ...row,
    }),
  ];
  const stored = { series, day, etag: '"one"', ical: "" };
  fake.event = (path, init) => {
    const url = new URL(path, "https://stube.example");
    expect(url.pathname).toBe(events + "/" + id);
    if (!init?.method) {
      const named = url.searchParams.get("recurrence_id");
      if (named !== null) expect(named).toBe(recurrence);
      return Response.json({
        etag: stored.etag,
        ical: stored.ical,
        event: url.searchParams.has("and_following")
          ? rest
          : named === null
            ? stored.series
            : stored.day,
        has_reminder: reminder,
      });
    }
    const answer = answers.shift() ?? 200;
    if (!answer) throw new Error("Lost response");
    if (answer instanceof Response) return answer;
    if (answer !== 200) return Fake.problem(answer, "Refused");
    return Response.json({ id, etag: '"two"', event: stored.day });
  };
  const view = fake.open();
  const title = () => view.findByRole("button", { name: "Choir" });
  const press = (name: string) =>
    fireEvent.click(view.getByRole("button", { name }));
  const type = (label: string, value: string) =>
    fireEvent.input(view.getByLabelText(label), { target: { value } });
  const value = (label: string) =>
    (view.getByLabelText(label) as HTMLInputElement).value;
  const choose = async (
    what: "Only this day" | "All days" | typeof FOLLOWING,
  ) => {
    await fireEvent.click(await title());
    await edit(view);
    await view.findByRole("dialog");
    await press(what);
    await view.findByRole("form", { name: "Choir" });
  };
  const header = (n: number, name: string) =>
    new Headers(fake.sent[n]?.init.headers).get(name);
  return { fake, view, stored, title, press, type, value, choose, header };
}

const changedDays = (count: number) =>
  Response.json(
    {
      type: "urn:stube:problem:calendar:changed-days",
      title: "Changed days",
      changed_days: count,
    },
    { status: 409, headers: { "Content-Type": "application/problem+json" } },
  );

test("asks for this day or the whole series", async () => {
  const { fake, view, title, press, type, value, choose, header } = open();
  await choose("Only this day");
  expect(view.getByText("Only Wednesday, 17 March 2027")).toBeTruthy();
  expect(value("Starts on")).toBe("2027-03-17");
  expect(value("Starts at")).toBe("19:30");
  expect(view.queryByRole("combobox", { name: "Repeats" })).toBeNull();
  await type("Starts at", "20:00");
  await press("Save");
  await toCalendar(view);
  expect(fake.sent[0]?.init.method).toBe("PATCH");
  expect(header(0, "If-Match")).toBe('"one"');
  expect(header(0, "Idempotency-Key")).toBeTruthy();
  expect(fake.bodies[0]).toEqual({
    start: at("20:00"),
    end: at("21:30"),
    recurrence_id: recurrence,
  });
  await waitFor(async () => {
    expect(document.activeElement).toBe(await title());
  });

  await choose("All days");
  expect(value("Starts on")).toBe("2027-03-03");
  await type("Place", "Town hall");
  await press("Save");
  await toCalendar(view);
  expect(fake.bodies[1]).toEqual({ location: "Town hall" });
});

test("changes this and all following days", async () => {
  // The day itself was moved to half past eight. The form is about the series.
  const { fake, view, stored, press, type, value, choose } = open({
    row: { start: local("2027-03-17T20:30:00"), changed: true },
  });
  stored.ical = [
    "RECURRENCE-ID;TZID=Europe/Berlin:20270310T193000",
    "RECURRENCE-ID;TZID=Europe/Berlin:20270324T193000",
  ].join("\r\n");
  await choose(FOLLOWING);
  expect(
    view.getByText(
      /^This and all following days, from Wednesday, 17 March 2027/,
    ),
  ).toBeTruthy();
  expect(value("Starts at")).toBe("19:30");
  expect(view.getByRole("combobox", { name: "Repeats" })).toBeTruthy();
  expect(
    view.getByRole("button", { name: `Delete ${low(FOLLOWING)}` }),
  ).toBeTruthy();
  expect(await axeViolations(view.container)).toEqual([]);
  // One day changed alone is before it, one after it.
  await fireEvent.click(view.getByRole("combobox", { name: "Reminder" }));
  await fireEvent.click(
    view.getByRole("option", { name: "10 minutes before" }),
  );
  await view.findByText(/^1 day was changed on its own/);
  await press("Cancel");
  await press("Discard");
  await toCalendar(view);

  await choose(FOLLOWING);
  await type("Starts at", "20:00");
  await press("Save");
  await toCalendar(view);
  expect(fake.bodies).toEqual([
    {
      start: at("20:00"),
      end: at("21:30"),
      recurrence_id: recurrence,
      and_following: true,
    },
  ]);
});

test("goes back from the question with what was typed", async () => {
  const { fake, view, press, type, value, choose } = open({
    answers: [changedDays(1)],
  });
  await choose(FOLLOWING);
  await type("Title", "Band");
  await type("Notes", "Bring water");
  await type("Starts at", "18:00");
  await press("Save");
  await view.findByRole("dialog", { name: "Lose 1 changed day?" });
  await userEvent.keyboard("{Escape}");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(["Title", "Notes", "Starts at"].map(value)).toEqual([
    "Band",
    "Bring water",
    "18:00",
  ]);
  // The start as it was asks nothing, and the day keeps its change.
  await type("Starts at", "19:30");
  await press("Save");
  await toCalendar(view);
  expect(fake.bodies[1]).toEqual({
    title: "Band",
    notes: "Bring water",
    recurrence_id: recurrence,
    and_following: true,
  });
});

test("the first day of a series has two choices", async () => {
  const { view, title } = open({ row: { first: true } });
  await fireEvent.click(await title());
  await edit(view);
  await view.findByRole("dialog");
  expect(view.queryByRole("button", { name: FOLLOWING })).toBeNull();
  expect(view.getByRole("button", { name: "All days" })).toBeTruthy();
});

test("the choice of days works with the keyboard and fits a phone", async () => {
  const { view, title } = open();
  (await title()).focus();
  await userEvent.keyboard("{Enter}");
  await view.findByRole("article");
  await userEvent.keyboard("{Tab}{Enter}");
  const dialog = await view.findByRole("dialog");
  expect(dialog.scrollWidth).toBe(dialog.clientWidth);
  expect(await axeViolations(view.container)).toEqual([]);
  const third = view.getByRole("button", { name: FOLLOWING });
  for (let n = 0; n < 4 && document.activeElement !== third; n++)
    await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(third);
  await userEvent.keyboard("{Enter}");
  await view.findByRole("form", { name: "Choir" });
  expect(view.getByText(/^This and all following days, from/)).toBeTruthy();
});

test("says why a series cannot be split", async () => {
  const detail = "You can still change or delete only this day, or all days.";
  const { fake, view, title, press } = open();
  const answer = fake.event;
  fake.event = (path, init) =>
    path.includes("and_following")
      ? Response.json(
          { title: "Validation failed", errors: [{ pointer: "", detail }] },
          {
            status: 400,
            headers: { "Content-Type": "application/problem+json" },
          },
        )
      : answer(path, init);
  await fireEvent.click(await title());
  await edit(view);
  await view.findByRole("dialog");
  await press(FOLLOWING);
  expect((await view.findByRole("alert")).textContent).toBe(detail);
});

test("opens an event without a repeat at once and sends nothing unchanged", async () => {
  const { fake, view, title, press } = open({
    row: { repeats: false, recurrence_id: null },
    series: day,
  });
  await fireEvent.click(await title());
  await edit(view);
  await view.findByRole("form", { name: "Choir" });
  expect(view.queryByRole("dialog")).toBeNull();
  await press("Save");
  await toCalendar(view);
  expect(fake.sent).toHaveLength(0);
});

test("opens all of an event that repeats too often", async () => {
  const { view, title } = open({
    row: { too_often: true, recurrence_id: null },
  });
  await fireEvent.click(await title());
  await edit(view);
  await view.findByRole("form", { name: "Choir" });
  expect(view.getByText(/^All days of this event/)).toBeTruthy();
});

test("keeps a repeat it cannot show", async () => {
  const { fake, view, press, type, choose } = open({
    series: { ...choir, repeat: { frequency: "custom", interval: 1 } },
  });
  await choose("All days");
  expect(view.getByRole("combobox", { name: "Repeats" }).textContent).toContain(
    "By its own rule, as before",
  );
  await type("Title", "Big choir");
  await press("Save");
  await toCalendar(view);
  expect(fake.bodies[0]).toEqual({ title: "Big choir" });
});

test("shows where another repeat is needed", async () => {
  const refusal = Response.json(
    {
      title: "Validation failed",
      errors: [{ pointer: "/repeat", detail: "Choose a new repeat." }],
    },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );
  const { view, press, type, choose } = open({
    series: { ...choir, repeat: { frequency: "custom", interval: 1 } },
    answers: [refusal],
  });
  await choose("All days");
  await type("Starts on", "2027-03-04");
  await press("Save");
  await view.findByText("Choose a new repeat.");
});

test("says how many changed days would be lost", async () => {
  const { fake, view, press, type, value, choose, header } = open({
    answers: [changedDays(2), changedDays(2)],
  });
  await choose("All days");
  await type("Starts at", "18:00");
  await press("Save");
  await view.findByRole("dialog", { name: "Lose 2 changed days?" });
  await press("Keep editing");
  expect(value("Starts at")).toBe("18:00");

  await press("Save");
  await view.findByRole("dialog");
  await press("Save anyway");
  await toCalendar(view);
  expect(fake.bodies.map((body) => body["discard_changed_days"])).toEqual([
    undefined,
    undefined,
    true,
  ]);
  expect(header(2, "Idempotency-Key")).not.toBe(header(1, "Idempotency-Key"));
});

test("shows the newer version after a conflict", async () => {
  const { fake, view, stored, press, type, value, choose, header } = open({
    answers: [412],
  });
  await choose("Only this day");
  await type("Title", "Choir and tea");
  await type("Starts at", "20:00");
  stored.day = { ...day, location: "Town hall" };
  stored.etag = '"newer"';
  await press("Save");
  const alert = await view.findByRole("alert");
  expect(alert.textContent).toContain("Someone else changed this event");
  expect(alert.textContent).toContain("Choir and tea");
  expect(alert.textContent).toContain("17 March 2027, 20:00");
  expect(value("Title")).toBe("Choir");
  expect(value("Place")).toBe("Town hall");

  await type("Title", "Choir and tea");
  await press("Save");
  await toCalendar(view);
  expect(header(1, "If-Match")).toBe('"newer"');
  expect(fake.bodies[1]).toEqual({
    title: "Choir and tea",
    recurrence_id: recurrence,
  });
});

test("retries the same change", async () => {
  const { fake, view, press, type, choose } = open({ answers: [0] });
  await choose("Only this day");
  await type("Notes", "Bring water");
  await press("Save");
  expect((await view.findByRole("alert")).textContent).toContain("only once");
  await press("Try again");
  await toCalendar(view);
  expect(fake.sent).toHaveLength(2);
  expect(fake.sent[1]).toEqual(fake.sent[0]);
});

test("a denied change clears the calendar", async () => {
  const { view, press, type, choose } = open({ answers: [403] });
  await choose("Only this day");
  await type("Title", "Choir and tea");
  await press("Save");
  await view.findByText("Refused");
  expect(view.queryByRole("form")).toBeNull();
  expect(view.queryByRole("grid")).toBeNull();
  expect(view.queryByText("Choir")).toBeNull();
});

test("says so when the event is gone", async () => {
  const { fake, view, press, type, choose } = open({ answers: [404] });
  await choose("Only this day");
  await type("Title", "Choir and tea");
  fake.days = [];
  await press("Save");
  await view.findByText(/not on that day any more, so nothing was saved/);
  await press("Close");
  await view.findByText("“Choir” is not on that day any more.");
});

test("an event it cannot show can still be deleted", async () => {
  const { view, title } = open({
    row: { repeats: false, recurrence_id: null },
    series: null,
    reminder: true,
  });
  await fireEvent.click(await title());
  await view.findByText(/cannot show the details/);
  expect(view.getByText(/added a reminder. It stays/)).toBeTruthy();
  expect(view.queryByRole("button", { name: "Save" })).toBeNull();
  expect(view.queryByLabelText("Title")).toBeNull();
  expect(view.getByRole("button", { name: "Delete event" })).toBeTruthy();
});

test("an open event fits a narrow window and large text", async () => {
  document.documentElement.style.fontSize = "200%";
  try {
    const { view, press, type, choose } = open({
      reminder: true,
      answers: [412],
    });
    await choose("All days");
    await type("Title", "Donaudampfschifffahrtsgesellschaft".repeat(3));
    await press("Save");
    await view.findByRole("alert");
    const section = view.container.querySelector("section");
    expect(section?.scrollWidth).toBe(section?.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
  } finally {
    document.documentElement.style.fontSize = "";
  }
});
