import type { BoundFunctions, queries } from "@testing-library/dom";
import { cleanup, fireEvent, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import type { Calendar } from "../src/api.ts";
import { loadTexts } from "../src/texts/index.ts";
import { club, Fake, own, place } from "./fake.ts";

type Subscription = NonNullable<Calendar["subscription"]>;

const yesterday = () => new Date(2027, 2, 16, 14, 7).toISOString();
const sub = (more: Partial<Subscription> = {}): Subscription => ({
  state: "current",
  refreshed_at: yesterday(),
  ...more,
});

const OTHER = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b99";

function household(...more: Calendar[]) {
  const fake = new Fake();
  fake.calendars = [place(own, "private", "Private", "teal"), ...more];
  return fake;
}

const school = (
  more: Partial<Calendar> = {},
  id = club,
  name = "School",
) =>
  place(id, "added", name, "pink", {
    can_change: false,
    subscription: sub({ server: "example.org" }),
    ...more,
  });

async function list(view: ReturnType<Fake["open"]>, name = "Calendars") {
  await fireEvent.click(await view.findByRole("button", { name }));
  return within(await view.findByRole("dialog", { name }));
}

const row = (
  dialog: BoundFunctions<typeof queries>,
  name = "School",
): HTMLElement => {
  const found = dialog
    .getByRole("checkbox", { name })
    .closest("[data-calendar]");
  if (!(found instanceof HTMLElement))
    throw new Error(`Missing calendar row ${name}`);
  return found;
};

beforeEach(async () => {
  await page.viewport(360, 740);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  document.documentElement.style.removeProperty("--text-scale");
  await page.viewport(360, 740);
});

test("says when it was last refreshed", async () => {
  const fake = household(school());
  const view = fake.open();
  const panel = await list(view);
  const line = row(panel);
  expect(line.textContent).toContain("Subscribed");
  expect(line.textContent).toContain("Last refreshed yesterday at 14:07");
  expect(line.textContent).not.toContain("Could not refresh");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("says that the first read is on its way", async () => {
  const fake = household(
    school({ subscription: sub({ state: "waiting", refreshed_at: null }) }),
  );
  const view = fake.open();
  const panel = await list(view);
  const line = row(panel);
  expect(line.textContent).toContain("Subscribed");
  expect(line.textContent).toContain("Waiting for the first read");
  expect(line.textContent).not.toContain("Last refreshed");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("tells only the owner why", async () => {
  const fake = household(
    school({
      subscription: sub({
        state: "failing",
        problem: "unreachable",
      }),
    }),
    place(club.replace(/2$/, "3"), "added", "Other", "blue", {
      owner: OTHER,
      seen_by: "people",
      can_change: false,
      subscription: sub({
        state: "failing",
        problem: "unreachable",
        server: "hidden.example.org",
      }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const mine = row(panel);
  const theirs = row(panel, "Other");
  expect(mine.textContent).toContain("Could not refresh");
  expect(mine.textContent).toContain(
    "Stube could not reach the server. It tries again every hour.",
  );
  expect(mine.textContent).toContain(
    "enter a new address in the calendar’s menu",
  );
  expect(mine.textContent).toContain("Last refreshed yesterday at 14:07");
  expect(theirs.textContent).toContain("Could not refresh");
  expect(theirs.textContent).toContain("Last refreshed yesterday at 14:07");
  expect(theirs.textContent).not.toContain("could not reach the server");
  expect(theirs.textContent).not.toContain("hidden.example.org");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("shows a neutral text for a state and reason from a newer server", async () => {
  const fake = household(
    school({
      subscription: sub({
        state: "paused" as never,
        problem: "mystery" as never,
        server: "example.org",
      }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const line = row(panel);
  expect(line.textContent).toContain("Status not known");
  expect(line.textContent).toContain("Stube could not refresh this calendar.");
  expect(line.textContent).toContain("example.org");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("names the server that answered only to the owner", async () => {
  const fake = household(
    school({
      subscription: sub({
        server: "example.org",
        answered_by: "files.example.net",
      }),
    }),
    place(club.replace(/2$/, "3"), "added", "Club", "green", {
      subscription: sub({ server: "club.example.org" }),
    }),
    place(club.replace(/2$/, "4"), "added", "Other", "blue", {
      owner: OTHER,
      seen_by: "people",
      can_change: false,
      subscription: sub({
        server: "secret.example.org",
        answered_by: "other.example.net",
      }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  expect(row(panel).textContent).toContain(
    "example.org, answered by files.example.net",
  );
  expect(row(panel, "Club").textContent).toContain("club.example.org");
  expect(row(panel, "Club").textContent).not.toContain("answered by");
  expect(row(panel, "Other").textContent).not.toContain("secret.example.org");
  expect(row(panel, "Other").textContent).not.toContain("other.example.net");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("counts private events apart from unreadable ones and only for the owner", async () => {
  const fake = household(
    school({
      subscription: sub({
        state: "failing",
        problem: "damaged",
        skipped: 1,
        private: 3,
      }),
    }),
    place(club.replace(/2$/, "3"), "added", "Other", "blue", {
      owner: OTHER,
      seen_by: "people",
      can_change: false,
      subscription: sub({
        state: "failing",
        skipped: 2,
        private: 4,
      }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const mine = row(panel);
  expect(within(mine).getByText("3 private events are not shown")).toBeTruthy();
  expect(within(mine).getByText("1 event could not be read")).toBeTruthy();
  expect(row(panel, "Other").textContent).not.toContain("private events");
  expect(row(panel, "Other").textContent).not.toContain("could not be read");
  expect(await axeViolations(view.container)).toEqual([]);
});


test("shows singular counts", async () => {
  const fake = household(
    school({
      subscription: sub({
        state: "current",
        skipped: 1,
        private: 1,
      }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const line = row(panel);
  expect(within(line).getByText("1 private event is not shown")).toBeTruthy();
  expect(within(line).getByText("1 event could not be read")).toBeTruthy();
});


test("says that nobody's address is in use", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
    place(club.replace(/2$/, "3"), "added", "Other", "blue", {
      owner: OTHER,
      seen_by: "people",
      can_change: false,
      subscription: sub({ state: "stopped" }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  expect(row(panel).textContent).toContain("No longer refreshed");
  expect(row(panel).textContent).toContain(
    "Enter a new address in the calendar’s menu.",
  );
  expect(row(panel, "Other").textContent).toContain("No longer refreshed");
  expect(
    [...row(panel).querySelectorAll("svg use")].some((use) =>
      (use.getAttribute("href") ?? "").includes("icon-warning"),
    ),
  ).toBe(true);
  expect(row(panel, "Other").textContent).not.toContain("Enter a new address");
  await fireEvent.click(panel.getByRole("button", { name: "More for Other" }));
  const otherItems = view
    .getAllByRole("menuitem")
    .map((item) => item.textContent.trim());
  for (const ownerItem of [
    "Refresh now",
    "New address",
    "Share calendar",
    "Rename or change colour",
    "Unsubscribe",
  ])
    expect(otherItems).not.toContain(ownerItem);
  await fireEvent.keyDown(view.getByRole("menu"), { key: "Escape" });
  expect(await axeViolations(view.container)).toEqual([]);
});


test("says the calendar is too large without a number", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "failing", problem: "too_large" }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const text = row(panel).textContent;
  expect(text).toContain(
    "The calendar is too large for Stube. Ask the publisher for a smaller calendar, or enter another address.",
  );
  expect(text).not.toContain("5 MiB");
});


test("says to try again later with Refresh now", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "failing", problem: "answer" }),
    }),
    place(club.replace(/2$/, "3"), "added", "Other", "blue", {
      subscription: sub({ state: "failing", problem: "mystery" as never }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  expect(row(panel).textContent).toContain(
    "Try again later with Refresh now",
  );
  expect(row(panel, "Other").textContent).toContain(
    "Try again later with Refresh now",
  );
});


test("puts the state before the reason and the last good time with a warning icon", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "failing", problem: "unreachable" }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  const line = row(panel);
  const text = line.textContent;
  const state = text.indexOf("Could not refresh");
  const reason = text.indexOf("Stube could not reach the server");
  const refreshed = text.indexOf("Last refreshed");
  expect(state).toBeGreaterThan(-1);
  expect(reason).toBeGreaterThan(state);
  expect(refreshed).toBeGreaterThan(reason);
  expect(
    [...line.querySelectorAll("svg use")].some((use) =>
      (use.getAttribute("href") ?? "").includes("icon-warning"),
    ),
  ).toBe(true);
});


test("says what each failed read means", async () => {
  const cases = [
    {
      problem: "sealed",
      words:
        "Stube cannot open the stored address. The events stay. Enter a new address in the calendar’s menu.",
    },
    {
      problem: "private",
      words:
        "Stube cannot tell which events are private, so it did not read this calendar. Nothing was changed. Ask the publisher to mark private events clearly.",
    },
    {
      problem: "empty",
      words:
        "The calendar is empty, so Stube kept its events. The publisher may have cleared it by mistake. Ask the publisher, or unsubscribe in the calendar’s menu.",
    },
    {
      problem: "answer",
      words:
        "The server answered with an error. Stube tries again every hour. Try again later with Refresh now, or check the address at the publisher.",
    },
  ];
  for (const { problem, words } of cases) {
    const fake = household(
      school({
        subscription: sub({
          state: "failing",
          problem: problem as never,
          refreshed_at: yesterday(),
        }),
      }),
    );
    const view = fake.open();
    const panel = await list(view);
    expect(row(panel).textContent).toContain(words);
    cleanup();
  }
});


test("keeps a calendar’s menu centred on its name line", async () => {
  const fake = household(school());
  const view = fake.open();
  const panel = await list(view);
  for (const name of ["Private", "School"]) {
    const line = row(panel, name);
    const box = within(line)
      .getByRole("checkbox", { name })
      .closest(".row");
    const menu = within(line).getByRole("button", { name: `More for ${name}` });
    if (!(box instanceof HTMLElement)) throw new Error("Missing checkbox row");
    const a = box.getBoundingClientRect();
    const b = menu.getBoundingClientRect();
    expect(
      Math.abs((a.top + a.bottom) / 2 - (b.top + b.bottom) / 2),
    ).toBeLessThanOrEqual(2);
  }
});


test("speaks German and formal German", async () => {
  await loadTexts("de");
  const fake = household(
    school({
      subscription: sub({
        state: "failing",
        problem: "unreachable",
        server: "example.org",
        answered_by: "files.example.net",
        private: 3,
        skipped: 1,
      }),
    }),
  );
  const view = fake.open("de-DE");
  const panel = await list(view, "Kalender");
  const line = row(panel);
  expect(line.textContent).toContain("Abonniert");
  expect(line.textContent).toContain("Aktualisierung fehlgeschlagen");
  expect(line.textContent).toContain("Zuletzt aktualisiert gestern um 14:07");
  expect(line.textContent).toContain(
    "example.org, beantwortet von files.example.net",
  );
  expect(line.textContent).toContain(
    "3 private Termine werden nicht angezeigt",
  );
  expect(line.textContent).toContain("1 Termin konnte nicht gelesen werden");

  cleanup();
  await loadTexts("de-x-formal");
  const formal = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const formalView = formal.open("de-x-formal");
  const formalPanel = await list(formalView, "Kalender");
  expect(row(formalPanel).textContent).toContain(
    "Wird nicht mehr aktualisiert",
  );
  expect(row(formalPanel).textContent).toContain(
    "Geben Sie im Menü des Kalenders eine neue Adresse ein.",
  );
});


test("fits a phone with large text", async () => {
  const fake = household(
    school({
      subscription: sub({
        state: "failing",
        problem: "unreachable",
        server: "a-very-long-server-name.example.org",
        answered_by: "another-long-server.example.net",
        private: 3,
        skipped: 1,
      }),
    }),
  );
  const view = fake.open();
  await list(view);
  largeText(2);
  await tick();
  const dialog = view.getByRole("dialog");
  expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
  expect(await axeViolations(view.container)).toEqual([]);
});
