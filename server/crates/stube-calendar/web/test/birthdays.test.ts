import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import {
  action,
  calendar,
  club,
  Fake,
  newEvent,
  occurrence,
  own,
  place,
} from "./fake.ts";

beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await page.viewport(1100, 800);
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const uuid = (last: string) => `0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b${last}`;
const entry = `stube:calendar:birthdays:${uuid("30")}`;
/** The server names it in its own words, which the page does not show. */
const birthdays = place(entry, "private", "Name for other clients", "pink", {
  can_change: false,
  birthdays: true,
});
const birthday = (title: string, last: string, age: number | null) =>
  occurrence(title, "2027-03-17", "2027-03-18", {
    id: `stube:contacts:card:${uuid(last)}`,
    calendar: entry,
    repeats: true,
    recurrence_id: "2027-03-17",
    birthday: { age },
  });

function household() {
  const fake = new Fake();
  // First, as if it came first from the server.
  fake.calendars.unshift(birthdays);
  fake.days = [
    birthday("Robin", "41", 40),
    birthday("Kim", "42", null),
    occurrence("Dentist", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      calendar: own,
    }),
  ];
  return fake;
}
type View = ReturnType<Fake["open"]>;
const text = (element: Element | null | undefined) =>
  element?.textContent.replace(/\s+/g, " ").trim();
const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const offered = () =>
  [...(menu()?.querySelectorAll("[role=menuitem]") ?? [])].map(text);
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });
const opened = (fake: Fake) => fake.ctx.calls.openModule;
const CONTACT = {
  moduleId: "contacts",
  path: `/contact/stube:contacts:card:${uuid("41")}`,
};

test("shows a birthday with and without an age", async () => {
  const view = household().open();
  const robin = await view.findByRole("button", { name: "Robin" });
  expect(text(robin.closest("li"))).toBe("Robin Birthday, turns 40 Birthdays");
  const kim = view.getByRole("button", { name: "Kim" });
  expect(text(kim.closest("li"))).toBe("Kim Birthday Birthdays");
  // The same sign in the month, beside the colour. No lock: others can have the contact too.
  const day = document.querySelector('[data-day="2027-03-17"]');
  const signs = [...(day?.querySelectorAll(".title") ?? [])].map((title) => [
    text(title),
    title.querySelector("use")?.getAttribute("href")?.split("#")[1],
  ]);
  expect(signs).toEqual([
    // The words are for a screen reader. Others see the cake.
    ["Robin Birthday, turns 40", "icon-birthday"],
    ["Kim Birthday", "icon-birthday"],
    ["Dentist", "icon-lock"],
  ]);
  for (const said of day?.querySelectorAll(".said") ?? [])
    expect(said.getBoundingClientRect().width).toBeLessThanOrEqual(1);
  // Their own calendar stays the first, also for a screen reader.
  expect(text(day?.querySelector("[hidden]"))).toBe("Private, Birthdays");
  expect(document.body.textContent).not.toContain("Name for other clients");
  expect(await axeViolations(view.container)).toEqual([]);
});

test.each([
  ["day", 1100],
  ["week", 1100],
  ["work", 1100],
  ["day", 360],
  ["week", 360],
  ["month", 360],
])("says Birthday in words in %s at %i pixels", async (last, width) => {
  await page.viewport(width, 740);
  const fake = household();
  fake.last = last;
  const view = fake.open();
  const [first] = await view.findAllByRole("button", { name: /^Robin/ });
  // A week on a phone is a strip with the list of one day, like the month.
  if (last === "month" || (last === "week" && width < 560)) {
    await userEvent.click(view.getByRole("button", { name: /17 March 2027/ }));
    expect(text(first?.closest("li"))).toContain("Birthday, turns 40");
  } else {
    const names = view
      .getAllByRole("button", { name: /^(Robin|Kim), / })
      .map((button) => button.getAttribute("aria-label"));
    expect(names).toEqual([
      "Robin, Birthday, turns 40, Birthdays",
      "Kim, Birthday, Birthdays",
    ]);
  }
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
  expect(await axeViolations(view.container)).toEqual([]);
});

test("hides birthdays", async () => {
  const fake = household();
  const view = fake.open();
  await view.findByRole("button", { name: "Robin" });
  const groups = within(view.getByRole("group", { name: "Calendars to show" }))
    .getAllByRole("group")
    .map((group) => [
      text(group.querySelector("p")),
      ...within(group)
        .getAllByRole("checkbox")
        .map((box) => text((box as HTMLInputElement).labels?.[0])),
    ]);
  // At the end, and not under Only you.
  expect(groups.at(-1)).toEqual(["From Contacts", "Birthdays"]);
  expect(groups[0]).toEqual(["Only you", "Private"]);
  await fireEvent.click(view.getByRole("checkbox", { name: "Birthdays" }));
  expect(view.queryByRole("button", { name: "Robin" })).toBeNull();
  expect(view.getByRole("button", { name: "Dentist" })).toBeTruthy();
  await waitFor(() => {
    expect(fake.sent.map(({ path }) => path)).toEqual([
      `/api/calendar/v1/calendars/${uuid("30")}/display`,
    ]);
  });
  expect(fake.bodies).toEqual([{ hidden: true }]);
});

test("offers only the colour for Birthdays", async () => {
  const fake = household();
  const view = fake.open();
  await rightClick(
    await view.findByRole("button", { name: "More for Birthdays" }),
  );
  expect(offered()).toEqual(["Change colour for you"]);
  await userEvent.click(
    view.getByRole("menuitem", { name: "Change colour for you" }),
  );
  const dialog = within(
    await view.findByRole("dialog", { name: "Your colour for “Birthdays”" }),
  );
  await fireEvent.click(dialog.getByRole("radio", { name: "Green" }));
  await fireEvent.click(dialog.getByRole("button", { name: "Save" }));
  await waitFor(() => {
    expect(fake.bodies).toEqual([{ colour: "green" }]);
  });
});

test.each(["day", "month"])(
  "opens the contact of a birthday from %s",
  async (last) => {
    const fake = household();
    fake.last = last;
    const view = fake.open();
    const [robin] = await view.findAllByRole("button", { name: /^Robin/ });
    if (!robin) throw new Error("no birthday");
    await userEvent.click(robin);
    expect(opened(fake)).toEqual([CONTACT]);
    // No question which day, no form, and nothing asked about an event.
    expect(view.queryByRole("dialog")).toBeNull();
    expect(view.queryByRole("form")).toBeNull();
    expect(fake.ctx.route.path).toBe("/");
    expect(view.getAllByRole("button", { name: /^Robin/ })[0]).toBe(robin);
  },
);

test("offers no change of a birthday", async () => {
  const fake = household();
  const view = fake.open();
  await rightClick(await view.findByRole("button", { name: "Robin" }));
  expect(menu()?.getAttribute("aria-label")).toBe("Actions for Robin");
  expect(offered()).toEqual(["Open contact Enter"]);
  await userEvent.click(view.getByRole("menuitem", { name: /Open contact/ }));
  expect(opened(fake)).toEqual([CONTACT]);
  expect(fake.sent).toEqual([]);
});

test("says when the contact cannot be opened", async () => {
  const fake = household();
  const view = fake.open();
  const robin = await view.findByRole("button", { name: "Robin" });
  Object.defineProperty(fake.ctx, "openModule", {
    value: () => Promise.reject(new Error("no such app")),
  });
  await userEvent.click(robin);
  expect((await view.findByRole("alert")).textContent).toBe(
    "Could not open the contact “Robin”. Try again.",
  );
  expect(view.getByRole("button", { name: "Robin" })).toBeTruthy();
});

/** The calendars that a view lets a person choose from. */
const choices = (view: View) =>
  view
    .queryAllByRole("radio")
    .map((radio) =>
      (radio as HTMLInputElement).labels?.[0]?.textContent.trim(),
    );

test("never offers Birthdays to write into", async () => {
  const fake = household();
  fake.calendars.push(place(club, "added", "Club", "red"));
  let view = fake.open();
  await newEvent(view);
  await waitFor(() => {
    expect(choices(view)).toContain("Private");
  });
  expect(choices(view)).not.toContain("Birthdays");
  // It starts in their own calendar.
  expect(
    (view.getByRole("radio", { name: "Private" }) as HTMLInputElement).checked,
  ).toBe(true);
  cleanup();

  view = fake.open();
  await rightClick(await view.findByRole("button", { name: "Dentist" }));
  expect(offered().filter((item) => item?.startsWith("Move"))).toEqual([
    "Move to Household",
    "Move to Club",
  ]);
  cleanup();

  view = fake.open();
  await action(view, "Import");
  await view.findByText(/Choose|file/i, { selector: "button, label, h2" });
  expect(document.body.textContent).not.toContain("Birthdays");
});

test("offers nothing to write into with Birthdays alone", async () => {
  const fake = household();
  fake.calendars = [birthdays];
  fake.days = fake.days.slice(0, 2);
  const view = fake.open();
  await view.findByRole("button", { name: "Robin" });
  expect(
    (view.getByRole("button", { name: "New event" }) as HTMLButtonElement)
      .disabled,
  ).toBe(true);
  const free = document.querySelector('[data-day="2027-03-24"]');
  if (!free) throw new Error("no day");
  await rightClick(free);
  expect(menu()).toBeNull();
  await rightClick(view.getByRole("button", { name: "Robin" }));
  expect(offered()).toEqual(["Open contact Enter"]);
  await userEvent.keyboard("{Escape}");
  await userEvent.click(view.getByRole("button", { name: "More actions" }));
  expect(offered().filter((item) => item?.startsWith("Save"))).toEqual([]);
  expect(
    menu()
      ?.querySelector<HTMLButtonElement>("[role=menuitem]:disabled")
      ?.textContent.trim(),
  ).toBe("Import");
});

test("a new calendar does not start in the colour of Birthdays", async () => {
  const fake = household();
  fake.calendars = [
    { ...birthdays, colour: "purple" },
    place(calendar, "shared", "Household", "blue"),
    place(own, "private", "Private", "teal"),
  ];
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "New calendar" }),
  );
  const dialog = within(
    await view.findByRole("dialog", { name: "New calendar" }),
  );
  const purple = dialog.getByRole<HTMLInputElement>("radio", {
    name: "Purple",
  });
  expect(purple.checked).toBe(false);
});
