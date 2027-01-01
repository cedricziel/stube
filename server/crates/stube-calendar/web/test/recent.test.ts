import { cleanup, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { loadTexts } from "../src/texts/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import {
  calendar as household,
  club,
  Fake,
  occurrence,
  place,
  type Kept,
} from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00Z") });
  await page.viewport(360, 740);
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  document.body.replaceChildren();
  await page.viewport(360, 740);
});

const keptAt = "2027-01-02T13:05:00Z";
const until = "2027-02-01T13:05:00Z";
const id = "0190aa00-0000-7000-8000-000000000010";

function keep(
  fake: Fake,
  place: string,
  row: Pick<Kept, "id" | "name" | "reason" | "starts_at"> &
    Partial<Pick<Kept, "kept_at" | "restorable_until" | "event">>,
) {
  const kept: Kept = {
    kept_at: keptAt,
    restorable_until: until,
    ...row,
  };
  fake.deletions.set(place, [...(fake.deletions.get(place) ?? []), kept]);
  return kept;
}

async function openRecent(
  fake: Fake,
  options: {
    calendar?: string;
    menu?: string;
    panel?: RegExp | string;
    panelTitle?: string;
    more?: (name: string) => string;
    dialogTitle?: string;
    locale?: string;
    before?: () => void;
    zone?: string;
  } = {},
) {
  const view = fake.open(options.locale ?? "en-GB", "/", options.zone);
  await userEvent.click(
    await view.findByRole("button", {
      name: options.panel ?? /^Calendars/,
    }),
  );
  const panel = within(
    await view.findByRole("dialog", {
      name: options.panelTitle ?? "Calendars",
    }),
  );
  await userEvent.click(
    await panel.findByRole("button", {
      name: (options.more ?? ((name: string) => `More for ${name}`))(
        options.calendar ?? "Household",
      ),
    }),
  );
  const item = await view.findByRole("menuitem", {
    name: options.menu ?? "Recently deleted",
  });
  options.before?.();
  await userEvent.click(item);
  const dialog = within(
    await view.findByRole("dialog", {
      name: options.dialogTitle ?? "Recently deleted",
    }),
  );
  return { view, dialog };
}

async function sound(container: HTMLElement) {
  expect(await axeViolations(container)).toEqual([]);
  expect(container.scrollWidth).toBeLessThanOrEqual(container.clientWidth);
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(360);
}

test("restores a deleted event", async () => {
  const fake = new Fake();
  const event = occurrence(
    "Choir",
    "2027-03-17T09:00:00",
    "2027-03-17T10:00:00",
    {
      id: "stube:calendar:event:" + id,
      calendar: household,
    },
  );
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
    event,
  });
  const { view, dialog } = await openRecent(fake);
  await dialog.findByText("Choir");
  await userEvent.click(dialog.getByRole("button", { name: "Restore Choir" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByRole("button", { name: /Choir/ });
  expect(fake.ctx.calls.toast.at(-1)?.message).toBe("Event restored");
  const [post] = fake.sent.filter(({ init }) => init.method === "POST");
  expect(post?.path).toBe(
    `/api/calendar/v1/calendars/${household.slice(-36)}/deletions/d1/restore`,
  );
  expect(new Headers(post?.init.headers).get("Idempotency-Key")).toBeTruthy();
});

test("shows a hidden calendar again when an event comes back", async () => {
  const fake = new Fake();
  fake.calendars[0] = place(household, "shared", "Household", "blue", {
    hidden: true,
  });
  const event = occurrence(
    "Choir",
    "2027-03-17T09:00:00",
    "2027-03-17T10:00:00",
    {
      id: "stube:calendar:event:" + id,
      calendar: household,
    },
  );
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
    event,
  });
  const { view, dialog } = await openRecent(fake, {
    panel: /^Calendars/,
  });
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Choir" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByRole("button", { name: /Choir/ });
  const patch = fake.sent.find(({ init }) => init.method === "PATCH");
  expect(JSON.parse(patch?.init.body as string)).toEqual({ hidden: false });
});

test("says which version a row is", async () => {
  await page.viewport(360, 740);
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-15",
  });
  keep(fake, household, {
    id: "d2",
    name: "Dentist",
    reason: "replaced",
    starts_at: "2027-03-16T13:30:00Z",
  });
  keep(fake, household, {
    id: "d3",
    name: "Without a day",
    reason: "deleted",
    starts_at: null,
  });
  const { view, dialog } = await openRecent(fake, { zone: "Europe/Berlin" });
  await dialog.findByText(
    "Event on 15 March. Deleted on 2 January. Until 1 February.",
  );
  await dialog.findByText(
    "Event on 16 March. Version before the change on 2 January, 14:05. Until 1 February.",
  );
  await dialog.findByText("Deleted on 2 January. Until 1 February.");
  await sound(view.container);
});

test("asks before it replaces the current version", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "replaced",
    starts_at: "2027-03-17",
  });
  const { view, dialog } = await openRecent(fake);
  const restore = await dialog.findByRole("button", {
    name: "Restore Choir",
  });
  await userEvent.click(restore);
  const question = within(
    await view.findByRole("dialog", {
      name: "Restore the earlier version of “Choir”?",
    }),
  );
  question.getByText(
    "If the event is still there, this replaces its current version. The current version is kept in Recently deleted.",
  );
  expect(fake.sent.filter(({ init }) => init.method === "POST")).toEqual([]);
  await userEvent.click(question.getByRole("button", { name: "Cancel" }));
  await waitFor(() => {
    expect(view.getAllByRole("dialog")).toHaveLength(1);
  });
  expect(document.activeElement).toBe(restore);
  await userEvent.click(restore);
  await userEvent.click(
    await view.findByRole("button", { name: "Restore earlier version" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.sent.filter(({ init }) => init.method === "POST")).toHaveLength(
    1,
  );
});

test("says when it is too late", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
  });
  const { dialog } = await openRecent(fake);
  fake.next.push(() =>
    Fake.problem(404, "Not found", { type: "urn:stube:problem:not-found" }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Choir" }),
  );
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "“Choir” cannot be restored any more.",
  );
  expect(dialog.queryByRole("button", { name: "Restore Choir" })).toBeNull();
  dialog.getByRole("button", { name: "Close" });
});

test("says when an event cannot be read and when the calendar is full", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
  });
  const { dialog } = await openRecent(fake);
  fake.next.push(() =>
    Fake.problem(409, "Unreadable event", {
      type: "urn:stube:problem:calendar:unreadable",
    }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Choir" }),
  );
  expect((await dialog.findByRole("alert")).textContent).toBe(
    "“Choir” cannot be read, so it cannot be restored.",
  );
  fake.next.push(() =>
    Fake.problem(507, "No room", {
      type: "urn:stube:problem:insufficient-storage",
    }),
  );
  await userEvent.click(dialog.getByRole("button", { name: "Restore Choir" }));
  await waitFor(() => {
    expect(dialog.getByRole("alert").textContent).toBe(
      "Household is full. Delete an event there before you restore one.",
    );
  });
  dialog.getByRole("button", { name: "Restore Choir" });
});

test("says when access ended", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
  });
  const { view, dialog } = await openRecent(fake);
  fake.next.push(() =>
    Fake.problem(403, "Access revoked", {
      type: "urn:stube:problem:forbidden",
    }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Restore Choir" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByText("Access revoked");
});

test("offers nothing where you can only see", async () => {
  const fake = new Fake();
  fake.calendars[0] = place(household, "shared", "Household", "blue", {
    can_change: false,
  });
  const view = fake.open();
  await userEvent.click(
    await view.findByRole("button", { name: /^Calendars/ }),
  );
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  const box = await panel.findByRole("checkbox", { name: "Household" });
  box.focus();
  await userEvent.click(box, { button: "right" });
  await view.findByRole("menuitem", { name: "Save as a file" });
  expect(view.queryByRole("menuitem", { name: "Recently deleted" })).toBeNull();
  await userEvent.keyboard("{Escape}");
  const writable = await panel.findByRole("checkbox", { name: "Private" });
  writable.focus();
  await userEvent.click(writable, { button: "right" });
  await view.findByRole("menuitem", { name: "Recently deleted" });
});

test("is in the page's menu with one calendar", async () => {
  const fake = new Fake();
  const [only] = fake.calendars;
  if (!only) throw new Error("no calendar");
  fake.calendars = [only];
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
  });
  const view = fake.open();
  await userEvent.click(
    await view.findByRole("button", { name: "More actions" }),
  );
  await userEvent.click(
    await view.findByRole("menuitem", {
      name: "Recently deleted in Household",
    }),
  );
  const dialog = within(
    await view.findByRole("dialog", { name: "Recently deleted" }),
  );
  await dialog.findByRole("button", { name: "Restore Choir" });
});

test("offers nothing for a subscription or the birthday calendar", async () => {
  const fake = new Fake();
  fake.calendars.push(
    place(club, "added", "School", "pink", {
      can_change: true,
      subscription: { state: "current", refreshed_at: "2027-03-17T10:00:00Z" },
    }),
    place(
      "stube:calendar:birthdays:0190aa00-0000-7000-8000-000000000009",
      "private",
      "Birthdays",
      "grey",
      { can_change: true, birthdays: true },
    ),
  );
  const view = fake.open();
  await userEvent.click(
    await view.findByRole("button", { name: /^Calendars/ }),
  );
  const panel = within(await view.findByRole("dialog", { name: "Calendars" }));
  await userEvent.click(
    await panel.findByRole("button", { name: "More for School" }),
  );
  await view.findByRole("menuitem", { name: "New address" });
  expect(view.queryByRole("menuitem", { name: "Recently deleted" })).toBeNull();
  await userEvent.keyboard("{Escape}");
  await userEvent.click(
    await panel.findByRole("button", { name: "More for Birthdays" }),
  );
  await view.findByRole("menuitem", { name: "Change colour for you" });
  expect(view.queryByRole("menuitem", { name: "Recently deleted" })).toBeNull();
});

test("does not call an event unreadable while the first try still runs", async () => {
  const fake = new Fake();
  const event = occurrence(
    "Choir",
    "2027-03-17T09:00:00",
    "2027-03-17T10:00:00",
    {
      id: "stube:calendar:event:" + id,
      calendar: household,
    },
  );
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-17",
    event,
  });
  const { view, dialog } = await openRecent(fake);
  const restore = () =>
    userEvent.click(dialog.getByRole("button", { name: "Restore Choir" }));
  await dialog.findByRole("button", { name: "Restore Choir" });
  fake.next.push(() => Promise.reject(new Error("lost")));
  await restore();
  await dialog.findByText(/not known whether it was restored/);
  fake.next.push(() =>
    Fake.problem(409, "Conflict", { type: "urn:stube:problem:conflict" }),
  );
  await restore();
  await waitFor(() => {
    expect(fake.sent.filter(({ init }) => init.method === "POST")).toHaveLength(
      2,
    );
  });
  await waitFor(() => {
    expect(dialog.getByRole("alert").textContent).toContain(
      "not known whether it was restored",
    );
  });
  expect(dialog.queryByText(/cannot be read/)).toBeNull();
  await restore();
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await view.findByRole("button", { name: /Choir/ });
  const keys = fake.sent
    .filter(({ init }) => init.method === "POST")
    .map(({ init }) => new Headers(init.headers).get("Idempotency-Key"));
  expect(new Set(keys).size).toBe(1);
});

test("says the year of an event that is not in this one", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2026-03-15",
  });
  keep(fake, household, {
    id: "d2",
    name: "Dentist",
    reason: "deleted",
    starts_at: "2027-12-31T23:30:00Z",
  });
  const { dialog } = await openRecent(fake, { zone: "Europe/Berlin" });
  await dialog.findByText(/^Event on 15 March 2026\. Deleted on 2 January\./);
  await dialog.findByText(/^Event on 1 January 2028\. Deleted on 2 January\./);
});

test("an all-day event keeps its day in every time zone", async () => {
  for (const zone of [
    "Pacific/Kiritimati",
    "America/Los_Angeles",
    "Europe/Berlin",
    "UTC",
  ]) {
    const fake = new Fake();
    keep(fake, household, {
      id: "d1",
      name: "Choir",
      reason: "deleted",
      starts_at: "2027-03-15",
    });
    const { dialog } = await openRecent(fake, { zone });
    await dialog.findByText(/^Event on 15 March\. Deleted on .* Until .*/);
    cleanup();
  }
});

test("loads more rows", async () => {
  const fake = new Fake();
  fake.deletionPageSize = 1;
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-15",
  });
  keep(fake, household, {
    id: "d2",
    name: "Dentist",
    reason: "replaced",
    starts_at: "2027-03-16",
  });
  const { dialog } = await openRecent(fake);
  await dialog.findByRole("button", { name: "Restore Choir" });
  expect(dialog.queryByText("Dentist")).toBeNull();
  await userEvent.click(dialog.getByRole("button", { name: "Show more" }));
  await dialog.findByRole("button", { name: "Restore Dentist" });
  expect(dialog.queryByRole("button", { name: "Show more" })).toBeNull();
});

test("opens at 360 pixels, passes axe and returns focus after closing", async () => {
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Choir",
    reason: "deleted",
    starts_at: "2027-03-15",
  });
  keep(fake, household, {
    id: "d2",
    name: "Dentist",
    reason: "replaced",
    starts_at: "2027-03-16T13:30:00Z",
  });
  const { view, dialog } = await openRecent(fake, { zone: "Europe/Berlin" });
  await dialog.findByText(
    "Event on 15 March. Deleted on 2 January. Until 1 February.",
  );
  await sound(view.container);
  await userEvent.click(dialog.getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  await waitFor(() => {
    expect(document.activeElement?.textContent).toContain("Calendars");
  });
  await sound(view.container);
});

test("says the menu and rows in German", async () => {
  await loadTexts("de");
  const fake = new Fake();
  keep(fake, household, {
    id: "d1",
    name: "Chor",
    reason: "deleted",
    starts_at: "2027-03-15",
  });
  keep(fake, household, {
    id: "d2",
    name: "Zahnarzt",
    reason: "replaced",
    starts_at: "2027-03-16T13:30:00Z",
  });
  const { view, dialog } = await openRecent(fake, {
    calendar: "Haushalt",
    menu: "Zuletzt gelöscht",
    panel: /^Kalender/,
    panelTitle: "Kalender",
    more: (name) => `Mehr zu ${name}`,
    dialogTitle: "Zuletzt gelöscht",
    locale: "de",
    zone: "Europe/Berlin",
  });
  await dialog.findByText(
    "Termin am 15. März. Gelöscht am 2. Januar. Bis 1. Februar.",
  );
  await dialog.findByText(
    "Termin am 16. März. Fassung vor der Änderung am 2. Januar, 14:05. Bis 1. Februar.",
  );
  await sound(view.container);
});

test("speaks formally in German", () => {
  expect(deFormal.recent.deleted("2. Januar", "15. März", "1. Februar")).toBe(
    de.recent.deleted("2. Januar", "15. März", "1. Februar"),
  );
  expect(deFormal.recent.full("Haushalt")).toBe(
    "In Haushalt ist kein Platz mehr. Löschen Sie dort einen Termin, bevor Sie einen wiederherstellen.",
  );
  expect(deFormal.recent.signedOut).toBe(
    "Sie sind abgemeldet. Laden Sie die Seite neu und melden Sie sich wieder an.",
  );
  expect(deFormal.recent.unknown).toContain("Versuchen Sie es noch einmal");
});
