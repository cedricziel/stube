import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Fields } from "../src/form.ts";
import type { Occurrence } from "../src/month.ts";
import { calendar, Fake, id, occurrence, own } from "./fake.ts";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

const here = Intl.DateTimeFormat().resolvedOptions().timeZone;
const at = (time: string, time_zone = here, day = "2027-03-17") => ({
  date_time: `${day}T${time}:00`,
  time_zone,
});
const concert: Fields = {
  calendar,
  title: "Concert",
  start: at("19:30"),
  end: at("21:00"),
  repeat: null,
  location: null,
  notes: null,
};
const recurrence = "2027-03-17T18:30:00Z";

/** One event on today, as the server keeps it. */
function open(
  fields: Partial<Fields> = {},
  row: Partial<Occurrence> = {},
  route = "/",
) {
  const fake = new Fake();
  const stored = { ...concert, ...fields };
  const days = { ...row };
  const show = () => {
    fake.days = [
      occurrence(stored.title, "2027-03-17T19:30:00", "2027-03-17T21:00:00", {
        ...days,
      }),
    ];
  };
  show();
  fake.event = (path, init) => {
    const query = new URL(path, "https://stube.example").searchParams;
    if (init?.method === "DELETE") {
      fake.days = [];
      return new Response(null, { status: 204 });
    }
    if (init?.method === "PATCH") {
      Object.assign(stored, {
        title: (JSON.parse(init.body as string) as Fields).title,
      });
      show();
    }
    return Response.json({
      id: "stube:calendar:event:" + id,
      etag: '"one"',
      ical: "",
      event: query.has("recurrence_id") ? { ...stored, repeat: null } : stored,
      has_reminder: false,
    });
  };
  const view = fake.open("en-GB", route);
  const click = async () => {
    await fireEvent.click(await view.findByRole("button", { name: /Concert/ }));
  };
  const button = (name: string) => view.getByRole("button", { name });
  return { fake, view, click, button };
}
/** What the short view says, by its names. */
const said = (article: HTMLElement) =>
  Object.fromEntries(
    [...article.querySelectorAll("dt")].map((name) => [
      name.textContent,
      name.nextElementSibling?.textContent.replace(/\s+/g, " ").trim(),
    ]),
  );
const spaces = (text: string) => text.replace(/\s+/g, " ");

test("a_click_shows_what_is_set_and_changes_on_edit", async () => {
  const { view, click, button } = open({
    location: "Town hall",
    notes: "Bring\nthe tickets",
  });
  await click();
  const article = await view.findByRole("article", { name: "Concert" });
  expect(view.queryByRole("form")).toBeNull();
  const words = said(article);
  expect(Object.keys(words)).toEqual(["When", "Place", "Calendar", "Notes"]);
  expect(words["When"]).toBe("Wednesday, 17 March 2027, 19:30–21:00");
  expect(words["Place"]).toBe("Town hall");
  expect(words["Calendar"]).toMatch(/^Household Everyone in your household/);
  expect(words["Notes"]).toBe("Bring the tickets");
  button("Delete event");
  expect(await axeViolations(article)).toEqual([]);
  await fireEvent.click(button("Edit"));
  await view.findByRole("form", { name: "Concert" });
});

test("another_time_zone_is_named_only_when_its_clock_differs", async () => {
  const same = open();
  await same.click();
  const article = await same.view.findByRole("article");
  expect(article.textContent).not.toContain(here);
  cleanup();
  const far = open({
    start: at("03:30", "Pacific/Kiritimati", "2027-03-18"),
    end: at("05:00", "Pacific/Kiritimati", "2027-03-18"),
  });
  await far.click();
  expect(said(await far.view.findByRole("article"))["When"]).toContain(
    "Thursday, 18 March 2027, 03:30–05:00 (Pacific/Kiritimati time)",
  );
});

test("an_event_of_whole_days_names_its_days", async () => {
  const { view, click } = open({
    start: { date: "2027-03-17" },
    end: { date: "2027-03-20" },
  });
  await click();
  const when = said(await view.findByRole("article"))["When"] ?? "";
  expect(spaces(when)).toMatch(
    /^Wednesday,? 17 March – Friday,? 19 March 2027 All day$/,
  );
});

test("a_day_of_a_repeating_event_opens_at_once_and_edit_asks_which", async () => {
  const { view, click, button } = open(
    { repeat: { frequency: "weekly", interval: 1, weekdays: ["we"] } },
    { repeats: true, recurrence_id: recurrence },
  );
  await click();
  const article = await view.findByRole("article", { name: "Concert" });
  expect(view.queryByRole("dialog")).toBeNull();
  expect(said(article)["Repeats"]).toBe("Every week, on Wednesday");
  button("Delete this day");
  await fireEvent.click(button("Edit"));
  const dialog = await view.findByRole("dialog");
  within(dialog).getByText("This event repeats. What do you want to change?");
  await fireEvent.click(button("All days"));
  const form = await view.findByRole("form", { name: "Concert" });
  within(form).getByText(/^All days of this event/);
});

test("saving_and_cancelling_lead_back_to_the_short_view", async () => {
  const { fake, view, click, button } = open();
  await click();
  await view.findByRole("article");
  await fireEvent.click(button("Edit"));
  await view.findByRole("form");
  await fireEvent.click(button("Cancel"));
  await view.findByRole("article", { name: "Concert" });

  await fireEvent.click(button("Edit"));
  await view.findByRole("form");
  await fireEvent.input(view.getByLabelText(/^Title/), {
    target: { value: "Concert in town" },
  });
  await fireEvent.click(button("Save"));
  await view.findByRole("article", { name: "Concert in town" });
  expect(fake.ctx.calls.toast.map(({ message }) => message)).toEqual([
    "Event saved",
  ]);
  await fireEvent.click(button("Close"));
  await waitFor(() => {
    expect(document.activeElement?.textContent).toContain("Concert in town");
  });
  expect(fake.ctx.route.path).toBe("/");
});

test("back_goes_from_the_form_to_the_short_view_to_the_calendar", async () => {
  const { fake, view, click, button } = open();
  await click();
  await view.findByRole("article");
  await fireEvent.click(button("Edit"));
  await view.findByRole("form");
  fake.ctx.navigate("/");
  await view.findByRole("article");
  expect(view.queryByRole("form")).toBeNull();
  fake.ctx.navigate("/");
  await view.findByRole("button", { name: /Concert/ });
  expect(view.queryByRole("article")).toBeNull();
});

test("the_short_view_deletes_after_a_question", async () => {
  const { fake, view, click, button } = open();
  await click();
  await view.findByRole("article");
  await fireEvent.click(button("Delete event"));
  const dialog = await view.findByRole("dialog");
  // Back closes the question first.
  fake.ctx.navigate("/");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(dialog.isConnected).toBe(false);
  await fireEvent.click(button("Delete event"));
  await fireEvent.click(
    within(await view.findByRole("dialog")).getByRole("button", {
      name: "Delete event",
    }),
  );
  await waitFor(() => {
    expect(view.queryByRole("article")).toBeNull();
  });
  await waitFor(() => {
    expect(fake.ctx.calls.toast.map(({ message }) => message)).toEqual([
      "Event deleted",
    ]);
  });
});

test("who_may_only_look_gets_the_view_without_edit", async () => {
  const { fake, view, click } = open();
  fake.calendars = fake.calendars.map((one) =>
    one.id === own ? one : { ...one, can_change: false },
  );
  await click();
  const article = await view.findByRole("article", { name: "Concert" });
  expect(
    within(article)
      .getAllByRole("button")
      .map(({ textContent }) => textContent.trim()),
  ).toEqual(["Close"]);
  within(article).getByText(/You can see events in Household/);
});

test("the_address_of_an_event_opens_the_short_view", async () => {
  const { view, button } = open({}, {}, `/event/${id}?day=2027-03-17`);
  await view.findByRole("article", { name: "Concert" });
  await fireEvent.click(button("Close"));
  const row = await view.findByRole("button", { name: /Concert/ });
  expect(row.ariaCurrent).toBe("true");
  await waitFor(() => {
    expect(document.activeElement).toBe(row);
  });
});

test("delete_stands_at_the_end_or_at_the_start_of_its_own_line", async () => {
  const { view, click, button } = open();
  await click();
  const edit = await view.findByRole("button", { name: "Edit" });
  const box = (item: HTMLElement) => item.getBoundingClientRect();
  const row = edit.parentElement;
  if (!row) throw new Error("no row");
  const last = button("Delete event");
  expect(box(last).right).toBeCloseTo(box(row).right, 0);

  row.style.inlineSize = `${String(box(last).width + 20)}px`;
  expect(box(last).top).toBeGreaterThan(box(edit).bottom - 1);
  expect(box(last).left).toBeCloseTo(box(edit).left, 0);
});
