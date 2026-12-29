import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Calendar } from "../src/api.ts";
import { action, club, Fake, occurrence, own, place } from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  await page.viewport(360, 740);
});

const PATH = `/api/calendar/v1/calendars/${club.slice(-36)}`;
const today = new Date().toISOString().slice(0, 10);

/** Answers each change in turn: a status, or 0 for a lost connection. */
async function open(
  events: number | Partial<Calendar>,
  ...answers: number[]
) {
  const fake = new Fake();
  const more = typeof events === "number" ? { events } : events;
  const calendar = place(club, "added", "Club", "red", more);
  fake.calendars.push(calendar);
  const days = [
    occurrence("Chess", `${today}T10:00:00`, `${today}T11:00:00`, {
      calendar: club,
    }),
  ];
  fake.days = days;
  fake.event = (_, init) => {
    const status = answers.shift() ?? 0;
    if (!status) throw new TypeError("Failed to fetch");
    if (status >= 400) return Fake.problem(status, "Refused");
    if (init?.method === "DELETE") {
      fake.calendars = fake.calendars.filter(({ id }) => id !== club);
      fake.days = [];
      fake.deleted = [
        { ...calendar, restorable_until: "2027-01-28T12:00:00Z" },
      ];
      return new Response(null, { status });
    }
    fake.deleted = [];
    fake.days = days;
    fake.calendars.push(calendar);
    return Response.json(calendar);
  };
  const view = fake.open();
  await view.findByRole("checkbox", { name: "Club" });
  const press = async (name: string) =>
    fireEvent.click(await view.findByRole("button", { name }));
  const pick = async (menu: string, name: string) => {
    await press(menu);
    await fireEvent.click(await view.findByRole("menuitem", { name }));
    return view.findByRole("dialog");
  };
  const ask = () => pick("More for Club", "Delete calendar");
  const list = () => pick("More actions", "Deleted calendars");
  return { fake, view, press, ask, list };
}

test("says that the others lose a shared calendar and do not get it back", async () => {
  const { ask } = await open({ events: 3, seen_by: "people" });
  expect((await ask()).textContent).toContain(
    "This deletes the calendar with its 3 events. The others no longer see it. You can restore it for 30 days under More actions, Deleted calendars. Then only you see it.",
  );
});

test("says how many events go and that they can come back", async () => {
  const { fake, view, press, ask } = await open(1212, 0, 204);
  const dialog = await ask();
  expect(dialog.textContent).toContain("Delete “Club”?");
  expect(dialog.textContent).toContain(
    "This deletes the calendar with its 1,212 events. You can restore it for 30 days",
  );
  expect(await axeViolations(view.container)).toEqual([]);
  await press("Cancel");
  expect(fake.sent).toEqual([]);

  await ask();
  await press("Delete calendar");
  await view.findByText(/it is deleted only once/);
  await press("Delete calendar");
  await waitFor(() => {
    expect(view.queryByRole("checkbox", { name: "Club" })).toBeNull();
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(view.queryAllByText("Chess")).toEqual([]);
  });
  expect(fake.sent.map(({ path }) => path)).toEqual([PATH, PATH]);
  expect(fake.sent[1]).toEqual(fake.sent[0]);
});

test("restores a calendar", async () => {
  const { fake, view, press, ask, list } = await open(1, 204, 0, 200);
  expect((await ask()).textContent).toContain("with its 1 event.");
  await press("Delete calendar");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const dialog = await list();
  await within(dialog).findByText("1 event, until 28 January 2027");
  expect(dialog.textContent).toContain("Only you see it then.");
  expect(await axeViolations(view.container)).toEqual([]);
  await press("Restore Club");
  await view.findByText(/it is restored only once/);
  await press("Restore Club");
  await view.findByRole("checkbox", { name: "Club" });
  expect(view.queryByRole("dialog")).toBeNull();
  await view.findAllByText("Chess");
  expect(fake.sent[1]?.path).toBe(PATH + "/restore");
  expect(fake.sent[2]).toEqual(fake.sent[1]);
});

test("says that nothing is deleted, or that it is too late", async () => {
  const { fake, view, press, list } = await open(0, 404, 403);
  await list();
  await view.findByText("You have no deleted calendars.");
  await press("Close");
  fake.deleted = [place(club, "added", "Club", "red")];
  await list();
  await view.findByRole("button", { name: "Restore Club" });
  fake.deleted = [];
  await press("Restore Club");
  await view.findByText("“Club” cannot be restored any more.");
  await press("Close");
  // The end of all access takes everything away.
  fake.deleted = [place(club, "added", "Club", "red")];
  await list();
  await press("Restore Club");
  await view.findByText("Refused");
  expect(view.queryByRole("checkbox")).toBeNull();
  expect(view.queryByText("Club")).toBeNull();
});

test("a guest has no deleted calendars, and nobody deletes the two", async () => {
  const { fake, view, press } = await open(0);
  await press("More for Private");
  await view.findByRole("menuitem", { name: "Change colour for you" });
  expect(view.queryByRole("menuitem", { name: "Delete calendar" })).toBeNull();
  fake.calendars = [place(own, "private", "Private", "teal")];
  await action(view, "Refresh");
  await waitFor(() => {
    expect(view.queryByRole("checkbox", { name: "Club" })).toBeNull();
  });
  await press("More actions");
  await view.findByRole("menuitem", { name: "Connect a phone" });
  expect(
    view.queryByRole("menuitem", { name: "Deleted calendars" }),
  ).toBeNull();
});

test("the list fits a phone in both themes", async () => {
  const { fake, view, list } = await open(0);
  await page.viewport(360, 740);
  fake.deleted = [place(club, "added", "Very".repeat(14), "red")];
  const dialog = await list();
  await within(dialog).findByRole("button", { name: /^Restore/ });
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset["theme"] = theme;
    expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
    expect(await axeViolations(view.container)).toEqual([]);
  }
  delete document.documentElement.dataset["theme"];
});
