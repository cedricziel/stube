import type { MountHandle } from "@stube/sdk";
import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { sayingDu } from "../../../../../web/packages/ui/test/german.ts";
import { mount } from "../src/index.ts";
import { de } from "../src/texts/de.ts";
import { deFormal } from "../src/texts/de-formal.ts";
import { en } from "../src/texts/en.ts";
import { loadTexts, type Texts } from "../src/texts/index.ts";
import { club, Fake, occurrence, own, place } from "./fake.ts";

let handle: MountHandle | undefined;
let el: HTMLElement;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  el = document.body.appendChild(document.createElement("div"));
});
afterEach(async () => {
  await handle?.unmount();
  handle = undefined;
  el.remove();
  await loadTexts("en");
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const birthdays =
  "stube:calendar:birthdays:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b30";

function household(last = "month") {
  const fake = new Fake();
  fake.last = last;
  fake.calendars.push(
    place(club, "added", "Verein", "green"),
    place(birthdays, "private", "Birthdays", "pink", {
      can_change: false,
      birthdays: true,
    }),
  );
  fake.days = [
    occurrence("Zahnarzt", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      calendar: own,
    }),
    occurrence("Robin", "2027-03-17", "2027-03-18", {
      id: "stube:contacts:card:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b41",
      calendar: birthdays,
      repeats: true,
      recurrence_id: "2027-03-17",
      birthday: { age: 40 },
    }),
  ];
  return fake;
}
async function open(fake = household(), locale = "de") {
  handle = await mount(el, fake.host(locale));
  await screen.findAllByRole("button", { name: /^Zahnarzt/ });
}
const text = (element: Element | null | undefined) =>
  element?.textContent.replace(/\s+/g, " ").trim();

test("opens the month in German", async () => {
  await page.viewport(1100, 800);
  await open();

  expect(el.lang).toBe("de");
  expect(screen.getByRole("heading", { name: "März 2027" })).toBeTruthy();
  expect(screen.getByRole("radiogroup", { name: "Ansicht" })).toBeTruthy();
  expect(
    screen.getByRole("button", {
      name: /^Mittwoch, 17\. März 2027, heute, 2 Termine/,
    }),
  ).toBeTruthy();
  const list = within(
    screen.getByRole("group", { name: "Kalender, die zu sehen sind" }),
  );
  for (const name of ["Privat", "Verein", "Haushalt", "Geburtstage"])
    expect(list.getByRole("checkbox", { name })).toBeTruthy();
  expect(await axeViolations(el)).toEqual([]);
});

test("names birthdays in German", async () => {
  await page.viewport(1100, 800);
  await open();
  const robin = screen.getByRole("button", { name: "Robin" });
  expect(text(robin.closest("li"))).toBe(
    "Robin Geburtstag, wird 40 Geburtstage",
  );
});

test("adds an event in German and says what is missing", async () => {
  await open();
  await userEvent.click(screen.getByRole("button", { name: "Neuer Termin" }));
  const form = within(
    await screen.findByRole("form", { name: "Neuer Termin" }),
  );
  await userEvent.click(form.getByRole("button", { name: "Speichern" }));
  expect(form.getByText("Gib einen Titel ein.")).toBeTruthy();
});

test("says in German that the server refused", async () => {
  const fake = household();
  await open(fake);
  fake.denied = 403;
  await userEvent.click(
    screen.getByRole("button", { name: "Weitere Aktionen" }),
  );
  await userEvent.click(
    await screen.findByRole("menuitem", { name: "Neu laden" }),
  );
  expect(text(await screen.findByRole("alert"))).toBe(
    "Das ging nicht: „Access revoked“",
  );
});

test.each(["month", "week", "work", "day"])(
  "fits the German %s on a small phone",
  async (view) => {
    await page.viewport(320, 640);
    await open(household(view));
    await waitFor(() => {
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(320);
    });
  },
);

test("asks before a shared calendar goes, with du and Sie", () => {
  const end = " wiederherstellen. Nach dem Wiederherstellen";
  const said = (texts: Texts) =>
    texts.deleteCalendar.description("3 Termine", true);
  expect(said(de)).toContain(`${end} siehst nur du ihn.`);
  expect(said(deFormal)).toContain(`${end} sehen nur Sie ihn.`);
  expect(sayingDu([said(deFormal)])).toBeNull();
});

/** Everything it says to a person; the texts that take a unit or an audience get a real one. */
const spoken = ({ reminders, deleteEvent, recent, ...rest }: Texts) => [
  rest,
  reminders.rings(false),
  reminders.before(2, "day"),
  reminders.dayBefore(1, "week", "9:00"),
  ...(["you", "people", "household"] as const).flatMap((who) => [
    deleteEvent.all(true, who),
    deleteEvent.one(who),
    deleteEvent.following(who),
  ]),
  recent.title,
  recent.in("x"),
  recent.description("x"),
  recent.deleted("2. Januar", "15. März", "1. Februar"),
  recent.replaced("2. Januar", "14:05", "15. März", "1. Februar"),
  recent.none,
  recent.loadFailed,
  recent.question("x"),
  recent.replaces,
  recent.confirm,
  recent.tooLate("x"),
  recent.full("x"),
  recent.unreadable("x"),
  recent.signedOut,
  recent.unknown,
];

test("says in German when events may be private", () => {
  expect(de.import.reasons.may_be_private.one).toBe(
    "Termin, der privat sein kann",
  );
  expect(de.import.reasons.may_be_private.many).toBe(
    "Termine, die privat sein können",
  );
  expect(de.import.reasons.may_be_private.why).toContain(
    "nicht erkennen, welche Termine",
  );
  expect(deFormal.import.reasons.may_be_private.why).toContain(
    "wenn Sie sie mitnehmen",
  );
  expect(de.import.withUnclearPrivate(1, "1 Termin")).toBe(
    "Auch 1 Termin mitnehmen, der privat sein kann",
  );
  expect(de.import.withUnclearPrivate(2, "2 Termine")).toBe(
    "Auch 2 Termine mitnehmen, von denen einige privat sein können",
  );
  expect(deFormal.import.withUnclearPrivate(1, "1 Termin")).toBe(
    "Auch 1 Termin mitnehmen, der privat sein kann",
  );
  expect(en.import.withUnclearPrivate(1, "1 event")).toBe(
    "Also import 1 event, which may be private",
  );
  expect(en.import.withUnclearPrivate(2, "2 events")).toBe(
    "Also import 2 events, some of which may be private",
  );
  expect(de.import.withUnclearNote).toContain("auch private Termine");
  expect(deFormal.import.withUnclearNote).toContain("auch private Termine");
});

test("speaks to a person who chose Sie", async () => {
  await page.viewport(1100, 800);
  await open(household(), "de-x-formal");
  expect(
    screen.getByRole("group", { name: "Kalender, die zu sehen sind" })
      .textContent,
  ).toContain("Nur Sie");
  expect(sayingDu(spoken(de))).not.toBeNull();
  expect(sayingDu(spoken(deFormal))).toBeNull();
});

/** The texts of a catalogue by their path; those with values are filled in. */
function said(texts: object, path = ""): [string, string][] {
  return Object.entries(texts).flatMap(([key, value]: [string, unknown]) => {
    const at = path + key;
    if (typeof value === "string") return [[at, value]];
    if (typeof value === "object" && value) return said(value, `${at}.`);
    return [];
  });
}

test("translates every text", () => {
  const english = new Map(said(en));
  const same = said(de).filter(
    ([at, words]) => words && english.get(at) === words,
  );
  expect(same).toEqual([
    ["naming.name", "Name"],
    ["naming.colours.orange", "Orange"],
  ]);
});
