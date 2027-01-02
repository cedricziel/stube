import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { page } from "vitest/browser";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Calendar } from "../src/api.ts";
import { loadTexts, texts } from "../src/texts/index.ts";
import {
  action,
  calendar,
  club,
  edit,
  events,
  Fake,
  newEvent,
  occurrence,
  own,
  place,
} from "./fake.ts";

type Subscription = NonNullable<Calendar["subscription"]>;

const yesterday = () => new Date(2027, 2, 16, 14, 7).toISOString();
function found<T>(value: T | null | undefined, what: string): T {
  if (value == null) throw new Error(`Missing ${what}`);
  return value;
}

const sub = (more: Partial<Subscription> = {}): Subscription => ({
  state: "current",
  refreshed_at: yesterday(),
  server: "example.org",
  ...more,
});

function household(
  settings: {
    can_change?: boolean;
    events?: number;
    more?: Partial<Calendar>;
  } = {},
) {
  const fake = new Fake();
  fake.calendars = [
    place(own, "private", "Private", "teal"),
    place(calendar, "shared", "Household", "blue"),
    place(club, "added", "School", "pink", {
      can_change: settings.can_change ?? false,
      subscription: sub(),
      events: settings.events ?? 3,
      ...settings.more,
    }),
  ];
  return fake;
}

async function list(view: ReturnType<Fake["open"]>) {
  await fireEvent.click(await view.findByRole("button", { name: "Calendars" }));
  return within(await view.findByRole("dialog", { name: "Calendars" }));
}

const moment = (time: string) => ({
  date_time: `2027-03-17T${time}:00`,
  time_zone: "Europe/Berlin",
});

const eventFields = (title: string, inCalendar = own) => ({
  calendar: inCalendar,
  title,
  start: moment("09:00"),
  end: moment("10:00"),
  repeat: null,
  location: "School",
  notes: null,
});

beforeAll(async () => {
  await import("../../../../../web/packages/ui/src/SharePanelBody.svelte");
}, 60_000);

beforeEach(async () => {
  await page.viewport(360, 740);
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  vi.useRealTimers();
  await page.viewport(360, 740);
});

test("shows a subscribed event without a way to change it", async () => {
  const fake = household({ can_change: false });
  fake.days = [
    occurrence("School trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
      cancelled: true,
    }),
  ];
  fake.event = (path) =>
    path.startsWith(events)
      ? Response.json({
          etag: '"one"',
          ical: "",
          event: eventFields("School trip", club),
          has_reminder: false,
        })
      : undefined;
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: /School trip/ }),
  );
  await view.findByRole("heading", { name: "School trip" });
  const article = found(view.container.querySelector("article"), "article");
  expect(article.textContent).toContain(
    "This event comes from a subscribed calendar, so it cannot be changed here.",
  );
  expect(article.textContent).not.toContain("Ask ");
  expect(
    document.querySelectorAll("article textarea, article input"),
  ).toHaveLength(0);
  expect(
    [...article.querySelectorAll("button")].map((button) =>
      button.textContent.trim(),
    ),
  ).toEqual(["Close"]);
  expect(await axeViolations(view.container)).toEqual([]);
});

test("is no choice for a new event, a move or an import", async () => {
  // Even a flag that says otherwise does not offer a subscribed calendar for writing.
  const fake = household({ can_change: true });
  fake.calendars.push(place(own.replace(/1$/, "2"), "added", "Club", "green"));
  fake.days = [
    occurrence("Practice", "2027-03-17T09:00:00", "2027-03-17T10:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: own,
    }),
  ];
  fake.event = (path) =>
    path.startsWith(events)
      ? Response.json({
          etag: '"one"',
          ical: "",
          event: eventFields("Practice"),
          has_reminder: false,
        })
      : undefined;
  const view = fake.open();
  const form = await newEvent(view);
  expect(view.queryByRole("radio", { name: "School" })).toBeNull();
  expect(form.textContent).not.toContain("School");
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));

  await view.findByRole("button", { name: "Practice" });
  await action(view, "Import");
  await view.findByRole("radiogroup", { name: "Import into" });
  expect(view.queryByRole("radio", { name: "School" })).toBeNull();
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));

  await fireEvent.click(await view.findByRole("button", { name: "Practice" }));
  await edit(view);
  const opened = await view.findByRole("form", { name: "Practice" });
  await fireEvent.click(
    within(opened).getByRole("button", { name: "Move to …" }),
  );
  const targets = view
    .getAllByRole("menuitem")
    .map((item) => item.textContent.trim());
  expect(targets).toContain("Household");
  expect(targets).not.toContain("School");
});

const ANNA = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21";

interface Share {
  id: string;
  etag?: string;
  subject: string;
  audience?: "members";
  role: string;
}

/** Lets the core keep shares of School. */
function shares(fake: Fake, start: Share[] = []) {
  let kept: Share[] = start;
  const made: Record<string, unknown>[] = [];
  const listed = (share: Share) => ({
    ...share,
    object: { id: club, type: "calendar/added", title: "School" },
    expires_at: null,
    created_at: "2027-03-01T10:00:00Z",
    created_by: fake.accountId,
  });
  fake.members = [
    { id: fake.accountId, display_name: "Me", role: "member" },
    { id: ANNA, display_name: "Anna", role: "member" },
  ];
  fake.core = (path, init) => {
    if (path === "/api/v1/authz/check") return Response.json({ allowed: true });
    if (!path.startsWith("/api/v1/shares")) return undefined;
    if (!init?.method || init.method === "GET")
      return Response.json({
        items: kept.map(listed),
        next_cursor: null,
      });
    if (init.method === "DELETE") {
      kept = kept.filter((share) => !path.includes(share.id));
      return new Response(null, { status: 204 });
    }
    const body = JSON.parse(init.body as string) as Omit<Share, "id" | "etag">;
    made.push({ method: init.method, ...body });
    const share = {
      id: `stube:core:share:${String(made.length)}`,
      etag: '"1"',
      ...body,
    };
    kept = [...kept, share];
    return Response.json(listed(share), { status: 201 });
  };
  return made;
}

async function openSharePanel(fake: Fake) {
  const view = fake.open();
  const listPanel = await list(view);
  await fireEvent.click(
    listPanel.getByRole("button", { name: "More for School" }),
  );
  await fireEvent.click(
    await view.findByRole("menuitem", { name: "Share calendar" }),
  );
  const dialog = await view.findByRole("dialog");
  const panel = within(dialog);
  const choose = async (name: string) => {
    await fireEvent.click(
      await panel.findByRole("combobox", { name: "Share with" }),
    );
    await fireEvent.click(await view.findByRole("option", { name }));
  };
  const press = (name: string) =>
    fireEvent.click(panel.getByRole("button", { name }));
  return { view, dialog, panel, choose, press };
}

test("shares only to see", async () => {
  const fake = household({ events: 3 });
  shares(fake);
  const { view, dialog, panel, choose, press } = await openSharePanel(fake);
  expect(dialog.textContent).toContain(
    "People you share it with can only see its events. Only you can share, rename or unsubscribe.",
  );
  await choose("Anna");
  expect(panel.queryByRole("combobox", { name: "Access" })).toBeNull();
  expect(dialog.textContent).not.toContain("Can change");
  await press("Share");
  const ask = await panel.findByText(/Anna will see all 3 events/);
  expect(ask.textContent).toBe(
    "Anna will see all 3 events in “School”, also those that are added later.",
  );
  expect(dialog.textContent).not.toMatch(/private/i);
  expect(await axeViolations(view.container)).toEqual([]);
});

test("tells of later events before a share and of no private ones", async () => {
  const fake = household({ events: 5 });
  const made = shares(fake);
  const { dialog, panel, choose, press } = await openSharePanel(fake);
  await choose("Everyone in the household");
  await press("Share");
  const ask = await panel.findByText(
    /Everyone in your household except guests/,
  );
  expect(ask.textContent).toBe(
    "Everyone in your household except guests will see all 5 events in “School”, also those that are added later, and people who join later too.",
  );
  expect(dialog.textContent).not.toMatch(/private/i);
  expect(dialog.textContent).not.toContain("marked private");
  expect(made).toEqual([]);
});

test("a subscribed cancelled event is shown as cancelled", async () => {
  const fake = household();
  fake.last = "month";
  fake.days = [
    occurrence("School trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
      cancelled: true,
    }),
  ];
  const view = fake.open();
  await view.findAllByText("School trip");
  const row = found(view.container.querySelector("ol li"), "day row");
  const button = found(
    row.querySelector<HTMLButtonElement>("button[data-event]"),
    "event button",
  );
  expect(getComputedStyle(button).textDecorationLine).toContain("line-through");
  expect(button.getAttribute("aria-label") ?? button.textContent).toMatch(
    /Cancelled/i,
  );
  expect(row.textContent).toContain("Cancelled");
  expect(await axeViolations(view.container)).toEqual([]);
});

test("asks before it stops following", async () => {
  const fake = household({ events: 42, more: { seen_by: "people" } });
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}` &&
      init?.method === "DELETE"
    ) {
      fake.calendars = fake.calendars.filter((one) => one.id !== club);
      return new Response(null, { status: 204 });
    }
    return undefined;
  };
  const view = fake.open();
  let panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Unsubscribe" }));
  let dialog = await view.findByRole("dialog", {
    name: "Stop following “School”?",
  });
  expect(dialog.textContent).toContain(
    "Its 42 events go from Stube. The calendar itself stays as it is. The others no longer see it. You can restore it for 30 days under More actions, Deleted calendars. Then only you see it.",
  );
  expect(
    within(dialog).getByRole("button", { name: "Unsubscribe" }),
  ).toBeTruthy();
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(fake.sent).toEqual([]);

  panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Unsubscribe" }));
  dialog = await view.findByRole("dialog", {
    name: "Stop following “School”?",
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Unsubscribe" }),
  );
  await waitFor(() => {
    expect(view.queryByText("School")).toBeNull();
  });
  expect(fake.sent.map(({ path, init }) => [init.method, path])).toEqual([
    ["DELETE", `/api/calendar/v1/calendars/${club.slice(-36)}`],
  ]);
  expect(
    new Headers(fake.sent[0]?.init.headers).get("Idempotency-Key"),
  ).toBeTruthy();
});

test("leaves the count out when the client has none", async () => {
  const fake = household({ events: 0 });
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Unsubscribe" }));
  const dialog = await view.findByRole("dialog", {
    name: "Stop following “School”?",
  });
  expect(dialog.textContent).toContain(
    "Its events go from Stube. The calendar itself stays as it is. You can restore it for 30 days under More actions, Deleted calendars.",
  );
  expect(dialog.textContent).not.toContain("0 events");
  expect(dialog.textContent).not.toContain("The others");
});

test("stops following after unsubscribing", async () => {
  await page.viewport(1100, 800);
  const fake = household();
  let lists = 0;
  const inner = fake.calendarList;
  fake.calendarList = (path, init) => {
    lists++;
    return inner(path, init);
  };
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
      init?.method === "POST"
    )
      return Response.json(
        fake.calendars.find((one) => one.id === club),
        { status: 202 },
      );
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}` &&
      init?.method === "DELETE"
    ) {
      fake.calendars = fake.calendars.filter((one) => one.id !== club);
      return new Response(null, { status: 204 });
    }
    return undefined;
  };
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  const refresh = async () => {
    await fireEvent.click(
      found(
        view.getAllByRole("button", { name: "More for School" })[0],
        "More for School",
      ),
    );
    await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  };
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  const advance = async (ms = 0) => {
    await vi.advanceTimersByTimeAsync(ms);
    for (let n = 0; n < 40; n++) {
      await Promise.resolve();
      await tick();
    }
  };
  await refresh();
  await advance();
  const before = lists;
  await fireEvent.click(
    found(
      view.getAllByRole("button", { name: "More for School" })[0],
      "More for School",
    ),
  );
  await fireEvent.click(view.getByRole("menuitem", { name: "Unsubscribe" }));
  await fireEvent.click(
    within(view.getByRole("dialog")).getByRole("button", {
      name: "Unsubscribe",
    }),
  );
  await advance();
  await advance(2_000);
  await advance();
  expect(lists).toBeGreaterThan(before);
  expect(view.queryAllByRole("alert")).toEqual([]);
});

test("tells a subscription's new owner what taking it over does", async () => {
  await page.viewport(1100, 800);
  const fake = household({
    more: {
      owner: null,
      can_take_over: true,
      seen_by: "household",
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    },
  });
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  await fireEvent.click(
    found(
      view.getAllByRole("button", { name: "More for School" })[0],
      "More for School",
    ),
  );
  await fireEvent.click(
    view.getByRole("menuitem", { name: "Take over calendar" }),
  );
  const dialog = view.getByRole("dialog");
  expect(dialog.textContent).toContain(
    "Its owner has left. You become its owner, so you can share, rename and unsubscribe it. Its events stay read-only. It refreshes again only after you enter a new address. Nobody else gets or loses access.",
  );
  expect(dialog.textContent).not.toContain("change its events");
  expect(dialog.textContent).not.toContain("share, rename and delete");
});

test("tells a subscription's new owner in German and formal German", async () => {
  await page.viewport(1100, 800);
  const cases = [
    {
      locale: "de-DE",
      localeName: "de",
      more: "Mehr zu School",
      action: "Kalender übernehmen",
      words:
        "Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann dir. Du kannst ihn teilen, umbenennen und das Abo beenden. Seine Termine bleiben schreibgeschützt. Er wird erst wieder aktualisiert, wenn du eine neue Adresse eingibst. Sonst ändert sich für niemanden der Zugriff.",
    },
    {
      locale: "de-x-formal",
      localeName: "de-x-formal",
      more: "Mehr zu School",
      action: "Kalender übernehmen",
      words:
        "Die Person, der dieser Kalender gehörte, ist nicht mehr da. Er gehört dann Ihnen. Sie können ihn teilen, umbenennen und das Abo beenden. Seine Termine bleiben schreibgeschützt. Er wird erst wieder aktualisiert, wenn Sie eine neue Adresse eingeben. Sonst ändert sich für niemanden der Zugriff.",
    },
  ];
  for (const { locale, localeName, more, action, words } of cases) {
    await loadTexts(localeName);
    const fake = household({
      more: {
        owner: null,
        can_take_over: true,
        seen_by: "household",
        subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
      },
    });
    const view = fake.open(locale);
    await view.findByRole("checkbox", { name: "School" });
    await fireEvent.click(
      found(view.getAllByRole("button", { name: more })[0], more),
    );
    await fireEvent.click(view.getByRole("menuitem", { name: action }));
    const dialog = view.getByRole("dialog");
    expect(dialog.textContent).toContain(words);
    expect(dialog.textContent).not.toContain("Termine ändern");
    cleanup();
    await loadTexts("en");
  }
});

test("speaks German about a subscription share in every case", async () => {
  const gain = (
    over: Partial<
      Parameters<
        ReturnType<typeof texts>["subscription"]["sharing"]["gains"]
      >[0]
    >,
  ) => ({
    who: "Anna",
    household: false,
    guest: false,
    role: "viewer",
    raised: false,
    ...over,
  });
  const counts = [0, 1, 5];
  await loadTexts("de");
  const de = texts().subscription.sharing.gains;
  expect(de(gain({}), "School", 0, "0")).toBe(
    "In „School“ sind noch keine Termine. Anna sieht dann alles, was dazukommt.",
  );
  expect(de(gain({}), "School", 1, "1")).toBe(
    "Anna sieht den einen Termin in „School“, auch was später hinzugefügt wird.",
  );
  expect(de(gain({}), "School", 5, "5")).toBe(
    "Anna sieht alle 5 Termine in „School“, auch die, die später hinzugefügt werden.",
  );
  const household = gain({ who: "Alle im Haushalt", household: true });
  expect(de(household, "School", 0, "0")).toBe(
    "In „School“ sind noch keine Termine. Alle im Haushalt außer Gästen sehen dann alles, was dazukommt. Das gilt auch für alle, die später beitreten.",
  );
  expect(de(household, "School", 1, "1")).toBe(
    "Alle im Haushalt außer Gästen sehen den einen Termin in „School“, auch was später hinzugefügt wird. Das gilt auch für alle, die später beitreten.",
  );
  expect(de(household, "School", 5, "5")).toBe(
    "Alle im Haushalt außer Gästen sehen alle 5 Termine in „School“, auch die, die später hinzugefügt werden. Das gilt auch für alle, die später beitreten.",
  );
  const guest = gain({ guest: true });
  expect(de(guest, "School", 0, "0")).toBe(
    "Anna ist Gast und sieht „School“ jetzt nicht. Als Mitglied sieht Anna dann alles, was dazukommt.",
  );
  expect(de(guest, "School", 1, "1")).toBe(
    "Anna ist Gast und sieht „School“ jetzt nicht. Als Mitglied sieht Anna den einen Termin in „School“, auch was später hinzugefügt wird.",
  );
  expect(de(guest, "School", 5, "5")).toBe(
    "Anna ist Gast und sieht „School“ jetzt nicht. Als Mitglied sieht Anna alle 5 Termine in „School“, auch die, die später hinzugefügt werden.",
  );
  await loadTexts("de-x-formal");
  const formal = texts().subscription.sharing.gains;
  for (const count of counts) {
    expect(formal(household, "School", count, String(count))).toBe(
      de(household, "School", count, String(count)),
    );
    expect(formal(guest, "School", count, String(count))).toBe(
      de(guest, "School", count, String(count)),
    );
  }
  expect(texts().subscription.problems.answer).toContain(
    "Stube versucht es jede Stunde erneut.",
  );
  await loadTexts("en");
  const en = texts().subscription.sharing.gains;
  expect(en(gain({}), "School", 0, "0")).toBe(
    "“School” has no events yet. Anna will see what is added.",
  );
  expect(en(household, "School", 0, "0")).toBe(
    "“School” has no events yet. Everyone in your household except guests will see what is added. That includes people who join later.",
  );
  expect(en(gain({}), "School", 1, "1")).toBe(
    "Anna will see the 1 event in “School”, also what is added later.",
  );
  expect(en(household, "School", 1, "1")).toBe(
    "Everyone in your household except guests will see the 1 event in “School”, also what is added later, and people who join later too.",
  );
  expect(en(gain({ guest: true }), "School", 0, "0")).toBe(
    "Anna is a guest and can’t see “School” now. As a member, Anna will see what is added.",
  );
});

test("keeps the German question for an ordinary calendar", async () => {
  await loadTexts("de");
  const raised = {
    who: "Anna",
    household: false,
    guest: false,
    role: "editor",
    raised: true,
  };
  expect(texts().sharing.gains(raised, "Club", 5, "5")).toMatch(
    /^Anna kann dann alle 5 Termine in „Club“ ändern\./,
  );
});

test("changes a role of an ordinary calendar when the server has no etag", async () => {
  const fake = household({ events: 3 });
  fake.calendars = fake.calendars.map((one) => {
    if (one.id !== club) return one;
    const { subscription: _subscription, ...rest } = one;
    return { ...rest, can_change: true };
  });
  const made = shares(fake, [
    { id: "stube:core:share:1", subject: ANNA, role: "viewer" },
  ]);
  const { view, panel } = await openSharePanel(fake);
  await fireEvent.click(
    await panel.findByRole("combobox", { name: "Access for Anna" }),
  );
  await fireEvent.click(
    await view.findByRole("option", { name: "Can change" }),
  );
  await panel.findByText(/Anna will be able to change all 3 events/);
  await fireEvent.click(panel.getByRole("button", { name: "Give access" }));
  await waitFor(() => {
    expect(made).toMatchObject([
      { method: "POST", subject: ANNA, role: "editor" },
    ]);
  });
});
