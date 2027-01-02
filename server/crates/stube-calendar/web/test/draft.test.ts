import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Fields } from "../src/form.ts";
import {
  action,
  calendar,
  edit,
  Fake,
  id,
  newEvent,
  occurrence,
  toCalendar,
} from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["Date"],
    now: new Date("2027-03-17T10:00:00"),
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const recurrence = "2027-03-17T18:30:00Z";
const at = (time: string) => ({
  date_time: `2027-03-17T${time}:00`,
  time_zone: "Europe/Berlin",
});
const day: Fields = {
  calendar,
  title: "Choir",
  start: at("19:30"),
  end: at("21:00"),
  repeat: null,
  location: null,
  notes: null,
};

/** The form of one day of Choir, or of a new event. */
async function open(what: "new" | "day", ...answers: (number | Response)[]) {
  const fake = new Fake();
  fake.days = [
    occurrence("Choir", "2027-03-17T19:30:00", "2027-03-17T21:00:00", {
      repeats: true,
      recurrence_id: recurrence,
    }),
  ];
  const stored = { event: day as Fields | undefined, etag: '"one"' };
  fake.event = (_, init) => {
    if (!init?.method)
      return (
        stored.event &&
        Response.json({ ...stored, ical: "", has_reminder: false })
      );
    const answer = answers.shift() ?? 200;
    if (!answer) throw new Error("Lost response");
    if (answer instanceof Response) return answer;
    if (answer >= 300) return Fake.problem(answer, "Refused");
    return Response.json({ id, etag: '"two"', event: day });
  };
  const view = fake.open("en-GB");
  const press = (name: string) =>
    fireEvent.click(view.getByRole("button", { name }));
  await view.findByRole("button", { name: "Choir" });
  if (what === "new") await newEvent(view);
  else {
    await press("Choir");
    await edit(view);
    await view.findByRole("dialog");
    await press("Only this day");
  }
  await view.findByRole("form");
  const type = (label: string, value: string) =>
    fireEvent.input(view.getByLabelText(label), { target: { value } });
  const value = (label: string) =>
    (view.getByLabelText(label) as HTMLInputElement).value;
  /** The page is looked at again, which loads the month. */
  const refresh = () => {
    document.dispatchEvent(new Event("visibilitychange"));
  };
  return { fake, view, stored, press, type, value, refresh };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 30));

test("a first day after an emptied last day is saved as shown", async () => {
  const { fake, view, press, type } = await open("new");
  await type("Title", "Holiday");
  await fireEvent.click(view.getByLabelText("All day"));
  await type("Last day", "");
  await type("First day", "2027-04-10");
  await type("Last day", "2027-04-12");
  await press("Save");
  await view.findByRole("grid");
  expect(fake.bodies[0]).toMatchObject({
    start: { date: "2027-04-10" },
    end: { date: "2027-04-13" },
  });
});

/** Opens the form while the month is still loading, and lets that load end in `status`. */
async function loadFails(status: number) {
  const { fake, view, press, type, refresh, value } = await open("new");
  await press("Cancel");
  let release: () => void = () => undefined;
  fake.hold = new Promise((resolve) => (release = resolve));
  refresh();
  await newEvent(view);
  await type("Title", "Dentist");
  fake.denied = status;
  fake.hold = undefined;
  release();
  await settled();
  return { view, value };
}

test.each([500, 503])(
  "a load that fails with %s keeps the open form",
  async (status) => {
    const { value } = await loadFails(status);
    expect(value("Title")).toBe("Dentist");
  },
);

test("a load without a sign-in keeps the open form and says so", async () => {
  const { view, value } = await loadFails(401);
  expect(value("Title")).toBe("Dentist");
  expect(await view.findByText(/You are signed out/)).toBeTruthy();
});

test("a load without access closes the form", async () => {
  const { view } = await loadFails(403);
  await waitFor(() => {
    expect(view.queryByRole("form")).toBeNull();
  });
  expect(view.queryByDisplayValue("Dentist")).toBeNull();
});

const forged = () =>
  Response.json(
    { type: "urn:stube:problem:web:csrf-failed", title: "Reload the page" },
    { status: 403, headers: { "Content-Type": "application/problem+json" } },
  );
test.each([
  ["the sign-in ended", 401],
  ["another tab signed in again", forged()],
])("a save keeps the draft when %s", async (_, answer) => {
  const { fake, view, press, type, value } = await open("day", answer);
  await type("Title", "Big choir");
  await press("Save");
  await view.findByText(/You are signed out/);
  expect(value("Title")).toBe("Big choir");
  expect(view.getByLabelText("Title").closest("fieldset:disabled")).toBeNull();
  await press("Save");
  await toCalendar(view);
  expect(fake.sent).toHaveLength(2);
});

test("a household switch still clears the draft", async () => {
  const fake = new Fake();
  const view = fake.open();
  await newEvent(view);
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Dentist" },
  });
  const end = vi.spyOn(fake.ctx.signal, "aborted", "get");
  end.mockReturnValue(true);
  fake.ctx.signal.dispatchEvent(new Event("abort"));
  await waitFor(() => {
    expect(view.queryByDisplayValue("Dentist")).toBeNull();
  });
});

test("the newer version stays until something is saved", async () => {
  const wrong = Response.json(
    {
      title: "Validation failed",
      errors: [{ pointer: "/title", detail: "Too long." }],
    },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );
  const { fake, view, stored, press, type } = await open(
    "day",
    412,
    wrong,
    412,
  );
  const entered = () => view.getByRole("alert").textContent;
  await type("Title", "Big choir");
  stored.etag = '"newer"';
  await press("Save");
  await view.findByText("You had entered:");
  // Nothing was entered again: that is not a save.
  await press("Save");
  expect(fake.sent).toHaveLength(1);
  await view.findByText(/Nothing is changed yet/);

  await type("Place", "Town hall");
  await press("Save");
  await view.findByText("Too long.");
  expect(entered()).toContain("Big choir");
  await press("Save");
  await waitFor(() => {
    expect(entered()).toContain("Town hall");
  });
  expect(entered()).toContain("Big choir");
});

test.each([
  ["after a conflict", 412],
  ["at once", 404],
])("shows what was typed when the day is gone %s", async (_, answer) => {
  const { view, stored, press, type } = await open("day", answer);
  await type("Notes", "Bring water");
  stored.event = undefined;
  await press("Save");
  await view.findByText(/not on that day any more/);
  expect(view.getByText("Bring water")).toBeTruthy();
  await press("Close");
  await view.findByRole("grid");
});

test("a deletion cannot be left while it runs, and ends in time", async () => {
  const { fake, view, press, type, value } = await open("day");
  await type("Title", "Big choir");
  await press("Delete this day");
  const dialog = within(await view.findByRole("dialog"));
  fake.hold = new Promise(() => undefined);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await fireEvent.click(
    dialog.getByRole("button", { name: "Delete this day" }),
  );
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  expect((cancel as HTMLButtonElement).disabled).toBe(true);
  const escape = new Event("cancel", { cancelable: true });
  view.getByRole("dialog").dispatchEvent(escape);
  expect(escape.defaultPrevented).toBe(true);
  await vi.advanceTimersByTimeAsync(30_000);
  vi.useRealTimers();
  await view.findByText(/not known whether it was deleted/);
  await fireEvent.click(cancel);
  expect(value("Title")).toBe("Big choir");
});

test("a save that never ends can be tried again", async () => {
  const { fake, view, press, type } = await open("day");
  await type("Title", "Big choir");
  fake.hold = new Promise(() => undefined);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await press("Save");
  await vi.advanceTimersByTimeAsync(30_000);
  vi.useRealTimers();
  await view.findByRole("button", { name: "Try again" });
});

test("goes to the day of a new event", async () => {
  const { view, press, type } = await open("new");
  const chosen = () =>
    view.getByRole("gridcell", { selected: true }).textContent;
  await type("Title", "Call");
  await type("Starts on", "2027-03-20");
  await press("Save");
  await view.findByRole("grid");
  expect(chosen()).toContain("20");
});

test("a title-only change keeps the chosen day", async () => {
  const { fake, view, stored, press, type } = await open("new");
  await press("Cancel");
  // An event over several days, opened from its second one.
  fake.days = [occurrence("Trip", "2027-03-16", "2027-03-20")];
  stored.event = {
    ...day,
    title: "Trip",
    start: { date: "2027-03-16" },
    end: { date: "2027-03-20" },
  };
  await action(view, "Refresh");
  await fireEvent.click(await view.findByRole("button", { name: "Trip" }));
  await edit(view);
  await view.findByRole("form");
  await type("Title", "Long trip");
  await press("Save");
  await toCalendar(view);
  expect(view.getByRole("gridcell", { selected: true }).textContent).toContain(
    "17",
  );
});

test("shows every reason that has no field of its own", async () => {
  const refusal = Response.json(
    {
      title: "Validation failed",
      errors: [
        { pointer: "/notes", detail: "Enter at most 20,000 characters." },
        { pointer: "/location", detail: "Use no control characters." },
        { pointer: "/repeat/weekdays", detail: "Choose the day it starts on." },
      ],
    },
    { status: 400, headers: { "Content-Type": "application/problem+json" } },
  );
  const { view, press, type } = await open("new", refusal);
  await type("Title", "Call");
  await press("Save");
  await view.findByText(/at most 20,000 characters/);
  expect(view.getByText(/no control characters/)).toBeTruthy();
  expect(view.getByText(/the day it starts on/)).toBeTruthy();
});

test("the list of time zones has the focus once it is asked for", async () => {
  const { view, press } = await open("new");
  await press("Change time zone");
  await waitFor(() => {
    expect(document.activeElement).toBe(
      view.getByRole("combobox", { name: "Time zone" }),
    );
  });
});

const routes = (fake: Fake) => fake.ctx.calls.navigate;
/** What the host does when the person goes back. */
const back = (fake: Fake) => {
  fake.ctx.navigate("/", { replace: true });
};

test("Back closes the form, and asks when something was typed", async () => {
  const { fake, view, press, type, value } = await open("new");
  expect(fake.ctx.route.path).toBe("/form");
  back(fake);
  await view.findByRole("grid");

  await newEvent(view);
  await type("Title", "Dentist");
  back(fake);
  await view.findByRole("dialog", { name: "Discard what you entered?" });
  expect(fake.ctx.route.path).toBe("/form");
  await press("Keep editing");
  expect(value("Title")).toBe("Dentist");
  back(fake);
  await view.findByRole("dialog");
  await press("Discard");
  await view.findByRole("grid");
  expect(fake.ctx.route.path).toBe("/");
});

test("cancel_asks_when_something_was_typed", async () => {
  const { fake, view, press, type, value } = await open("new");
  await type("Title", "Dentist");
  await press("Cancel");
  await view.findByRole("dialog", { name: "Discard what you entered?" });
  await press("Keep editing");
  expect(value("Title")).toBe("Dentist");
  await press("Cancel");
  await press("Discard");
  await view.findByRole("grid");
  expect(fake.ctx.route.path).toBe("/");

  await newEvent(view);
  await press("Cancel");
  await view.findByRole("grid");
  expect(view.queryByRole("dialog")).toBeNull();
});

test("closing a form replaces its route with the one behind it", async () => {
  const { fake, view, press } = await open("new");
  await press("Cancel");
  await view.findByRole("grid");
  await waitFor(() => {
    // The host takes that as a step back, so nothing is left over.
    expect(routes(fake)).toEqual([
      { path: "/form", replace: false },
      { path: "/", replace: true },
    ]);
  });
  // Forward leads to a form that is gone.
  fake.ctx.navigate("/form");
  await waitFor(() => {
    expect(fake.ctx.route.path).toBe("/");
  });
});

test("Back closes a question before the form", async () => {
  const { fake, view, press, type } = await open("day");
  await type("Title", "Big choir");
  await press("Delete this day");
  await view.findByRole("dialog");
  back(fake);
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(view.getByRole("form")).toBeTruthy();
  expect(fake.ctx.route.path).toBe("/form");

  // While the deletion runs, its answer is waited for.
  await press("Delete this day");
  fake.hold = new Promise(() => undefined);
  await fireEvent.click(
    within(view.getByRole("dialog")).getByRole("button", {
      name: "Delete this day",
    }),
  );
  back(fake);
  await settled();
  expect(view.getByRole("dialog")).toBeTruthy();
});

test("a draft that was given up is not asked about again", async () => {
  const { fake, view, press, type } = await open("new");
  const guarded = () => {
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  };
  await type("Title", "Dentist");
  // As on a household switch: every window is asked, then the page loads anew.
  fake.ctx.window.close();
  await view.findByRole("dialog", { name: "Discard what you entered?" });
  let during = true;
  fake.ctx.signal.addEventListener("abort", () => (during = guarded()));
  await press("Discard");
  await waitFor(() => {
    expect(fake.ctx.signal.aborted).toBe(true);
  });
  expect(during).toBe(false);
});

test.each(["W. Europe Standard Time", "Mein Berlin"])(
  "a change is saved once in the zone %s",
  async (time_zone) => {
    const { fake, view, stored, press, type } = await open("new");
    await press("Cancel");
    const at = (time: string) => ({
      date_time: `2027-03-17T${time}:00`,
      time_zone,
    });
    fake.days = [
      occurrence("Call", "2027-03-17T19:30:00", "2027-03-17T21:00:00"),
    ];
    stored.event = {
      ...day,
      title: "Call",
      start: at("19:30"),
      end: at("21:00"),
    };
    await action(view, "Refresh");
    await fireEvent.click(await view.findByRole("button", { name: "Call" }));
    await edit(view);
    await view.findByRole("form");
    await type("Starts on", "2027-03-18");
    await press("Save");
    await toCalendar(view);
    expect(fake.bodies).toHaveLength(1);
    expect(
      view.getByRole("gridcell", { selected: true }).textContent,
    ).toContain("18");
  },
);

test("a read that never ends does not lock the form", async () => {
  const { fake, view, press, type } = await open("day", 412);
  await type("Title", "Call");
  // The form asks for the newer version.
  fake.holdReads = new Promise(() => undefined);
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await press("Save");
  // In steps, as the second request starts after the first one is answered.
  for (let n = 0; n < 40; n++) await vi.advanceTimersByTimeAsync(1_000);
  vi.useRealTimers();
  await view.findByText(/Could not save/);
  expect(
    (view.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled,
  ).toBe(false);
});

test("closing the window or the page asks about a draft", async () => {
  const { fake, view, press, type } = await open("new");
  const leaving = () => {
    const event = new Event("beforeunload", { cancelable: true });
    window.dispatchEvent(event);
    return event.defaultPrevented;
  };
  expect(leaving()).toBe(false);
  await type("Title", "Dentist");
  expect(leaving()).toBe(true);
  fake.ctx.window.close();
  await view.findByRole("dialog", { name: "Discard what you entered?" });
  await press("Keep editing");
  await settled();
  expect(fake.ctx.signal.aborted).toBe(false);
  fake.ctx.window.close();
  await view.findByRole("dialog");
  await press("Discard");
  await waitFor(() => {
    expect(fake.ctx.signal.aborted).toBe(true);
  });
  expect(leaving()).toBe(false);
});
