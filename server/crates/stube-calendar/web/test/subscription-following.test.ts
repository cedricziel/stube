import { cleanup, fireEvent, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Calendar } from "../src/api.ts";
import { action, club, Fake, own, place, occurrence } from "./fake.ts";

type View = ReturnType<Fake["open"]>;

const choir = club.replace(/2$/, "3");
const before = new Date(2027, 2, 16, 14, 7).toISOString();
const now = new Date(2027, 2, 17, 10, 0).toISOString();
const school = (more: Partial<Calendar> = {}, id = club, name = "School") =>
  place(id, "added", name, "pink", {
    can_change: false,
    subscription: {
      state: "current",
      refreshed_at: before,
      server: "example.org",
    },
    ...more,
  });
const trip = (title: string, calendar = club, last = "20") =>
  occurrence(title, "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
    id: `stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b${last}`,
    calendar,
  });

/** Holds back an answer that the server has already decided on. */
class Slow extends Fake {
  late: (path: string, init?: RequestInit) => Promise<void> | undefined = () =>
    undefined;
  override host(locale: string, route = "/") {
    const ctx = super.host(locale, route);
    const answer = ctx.api.fetch.bind(ctx.api);
    ctx.api.fetch = async (path: string, init?: RequestInit) => {
      const held = this.late(path, init);
      const response = await answer(path, init);
      await held;
      return response;
    };
    return ctx;
  }
}

function household(...more: Calendar[]) {
  const fake = new Slow();
  fake.calendars = [place(own, "private", "Private", "teal"), ...more];
  fake.event = (path, init) => {
    const id = /calendars\/(.{36})\/(refresh|address)$/.exec(path)?.[1];
    if (id && init?.method !== undefined)
      return Response.json(
        fake.calendars.find((one) => one.id.endsWith(id)),
        { status: 202 },
      );
    if (init?.method !== "DELETE") return undefined;
    fake.calendars = fake.calendars.filter(
      (one) => !path.endsWith(one.id.slice(-36)),
    );
    return new Response(null, { status: 204 });
  };
  return fake;
}

const stored = (fake: Fake, id = club) => {
  fake.calendars = fake.calendars.map((one) =>
    one.id === id
      ? {
          ...one,
          subscription: {
            state: "current",
            refreshed_at: now,
            server: "example.org",
          },
        }
      : one,
  );
};

function hold() {
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  return {
    held,
    release: () => {
      release();
    },
  };
}

const realTimeout = window.setTimeout.bind(window);

/** Lets time pass. The browser reads each answer in a task of its own. */
async function settle(ms = 0) {
  await vi.advanceTimersByTimeAsync(ms);
  for (let round = 0; round < 8; round++) {
    for (let n = 0; n < 10; n++) await tick();
    await new Promise<void>((resolve) => {
      realTimeout(resolve, 0);
    });
    await vi.advanceTimersByTimeAsync(0);
  }
}

async function start(fake: Fake) {
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  await settle();
  return view;
}

async function choose(view: View, item: string, name = "School") {
  const more = view.getAllByRole("button", { name: `More for ${name}` })[0];
  if (!more) throw new Error(`Missing More for ${name}`);
  await fireEvent.click(more);
  await fireEvent.click(view.getByRole("menuitem", { name: item }));
  await settle();
}

const inDialog = (view: View, name: string) =>
  within(view.getByRole("dialog")).getByRole("button", { name });
const notices = (view: View) =>
  view.queryAllByRole("alert").map((one) => one.textContent);
const words = (view: View) => view.container.textContent;
const days = (path: string) => path.includes("/occurrences");

beforeEach(async () => {
  await page.viewport(1100, 800);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("keeps the newest events when two calendars are followed", async () => {
  const fake = household(school(), school({}, choir, "Choir"));
  const view = await start(fake);
  await choose(view, "Refresh now");
  await choose(view, "Refresh now", "Choir");
  const first = hold();
  fake.late = (path) => (days(path) ? first.held : undefined);
  stored(fake);
  fake.days = [trip("School trip")];
  await settle(2_000);
  fake.late = () => undefined;
  stored(fake, choir);
  fake.days = [...fake.days, trip("Choir trip", choir, "21")];
  await settle(2_000);
  expect(words(view)).toContain("Choir trip");
  first.release();
  await settle();
  expect(words(view)).toContain("Choir trip");
});

test("keeps the events of a page refresh over an older read", async () => {
  const fake = household(school());
  const view = await start(fake);
  await choose(view, "Refresh now");
  const first = hold();
  fake.late = (path) => (days(path) ? first.held : undefined);
  stored(fake);
  await settle(2_000);
  fake.late = () => undefined;
  fake.days = [trip("School trip")];
  await action(view, "Refresh");
  await settle();
  expect(words(view)).toContain("School trip");
  first.release();
  await settle();
  expect(words(view)).toContain("School trip");
});

test("says that a failing calendar failed again", async () => {
  const fake = household(
    school({
      subscription: {
        state: "failing",
        refreshed_at: before,
        problem: "unreachable",
        server: "example.org",
      },
    }),
  );
  const view = await start(fake);
  await choose(view, "Refresh now");
  for (let n = 0; n < 16; n++) await settle(2_000);
  expect(notices(view)).toEqual(["“School” could not be updated."]);
});

test.each([
  ["Rename or change colour", "list"],
  ["New address", "list"],
  ["New address", "events"],
])(
  "shows the end of the sign-in after %s closes, from the %s",
  async (item, from) => {
    const fake = household(school());
    fake.days = [trip("School trip")];
    const view = await start(fake);
    await choose(view, "Refresh now");
    await choose(view, item);
    if (from === "events") {
      stored(fake);
      fake.late = (path) => {
        if (days(path)) fake.denied = 401;
        return undefined;
      };
    } else fake.denied = 401;
    await settle(2_000);
    expect(view.getByRole("dialog")).toBeTruthy();
    expect(notices(view)).not.toContain("Stube is reading “School”.");
    await fireEvent.click(inDialog(view, "Cancel"));
    await settle();
    expect(words(view)).toContain("Access revoked");
    expect(words(view)).not.toContain("School trip");
  },
);

test("tells an open event form that the sign-in ended", async () => {
  const fake = household(school());
  const view = await start(fake);
  await choose(view, "Refresh now");
  await fireEvent.click(view.getByRole("button", { name: "New event" }));
  await settle();
  const form = view.getByRole("form", { name: "New event" });
  expect(form.textContent).not.toContain("You are signed out");
  fake.denied = 401;
  await settle(2_000);
  expect(form.textContent).toContain("You are signed out");
});

test.each([403, 404])(
  "clears the page when the new events answer %i",
  async (status) => {
    const fake = household(school());
    fake.days = [trip("School trip")];
    const view = await start(fake);
    await choose(view, "Refresh now");
    stored(fake);
    fake.late = (path) => {
      if (days(path)) fake.denied = status;
      return undefined;
    };
    await settle(2_000);
    expect(words(view)).toContain("Access revoked");
    expect(words(view)).not.toContain("School trip");
  },
);

test("shows events of a read that the page had not seen", async () => {
  const fake = household(school());
  const view = await start(fake);
  stored(fake);
  fake.days = [trip("School trip")];
  await choose(view, "Refresh now");
  for (let n = 0; n < 16; n++) await settle(2_000);
  expect(words(view)).toContain("School trip");
  expect(notices(view)).toEqual(["“School” was updated."]);
});

test("keeps the notice of a new address over an earlier refresh", async () => {
  const fake = household(school());
  const view = await start(fake);
  await choose(view, "Refresh now");
  await choose(view, "New address");
  await fireEvent.input(view.getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  const first = hold();
  stored(fake);
  fake.late = (path) => (days(path) ? first.held : undefined);
  await settle(2_000);
  await fireEvent.click(inDialog(view, "Change address"));
  await settle();
  first.release();
  await settle();
  expect(notices(view)).toEqual([
    "The address was changed. Stube is reading “School”.",
  ]);
});

test("leaves an unsubscribed calendar away when an older list arrives", async () => {
  const fake = household(school(), school({}, choir, "Choir"));
  const view = await start(fake);
  await choose(view, "Refresh now", "Choir");
  await choose(view, "Unsubscribe");
  const list = hold();
  fake.late = (path, init) =>
    /\/calendars(\?|$)/.test(path) && (init?.method ?? "GET") === "GET"
      ? list.held
      : undefined;
  await settle(2_000);
  fake.late = () => undefined;
  await fireEvent.click(inDialog(view, "Unsubscribe"));
  await settle();
  expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
  list.release();
  await settle();
  expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
});

test("does not report their own unsubscribing as a surprise", async () => {
  const fake = household(school());
  const view = await start(fake);
  await choose(view, "Refresh now");
  await choose(view, "Unsubscribe");
  const answer = hold();
  const first = hold();
  fake.late = (_path, init) =>
    init?.method === "DELETE" ? answer.held : undefined;
  await fireEvent.click(inDialog(view, "Unsubscribe"));
  await settle();
  fake.late = (path) => (days(path) ? first.held : undefined);
  await settle(2_000);
  fake.late = () => undefined;
  answer.release();
  await settle();
  first.release();
  await settle();
  expect(notices(view)).toEqual([]);
});
