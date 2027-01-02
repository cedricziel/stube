import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import type { Calendar } from "../src/api.ts";
import {
  action,
  club,
  edit,
  events,
  Fake,
  id,
  newEvent,
  occurrence,
  own,
  place,
} from "./fake.ts";

const ANNA = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21";
const BERT = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b22";
const GUEST = "stube:core:account:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b23";

// The sharing panel fetches its body when first drawn. On a busy machine that takes longer than a
// test waits for an element.
beforeAll(async () => {
  await import("../../../../../web/packages/ui/src/SharePanelBody.svelte");
}, 60_000);
beforeEach(async () => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date("2027-03-17T10:00:00") });
  await page.viewport(1100, 900);
});
afterEach(async () => {
  cleanup();
  vi.useRealTimers();
  await page.viewport(360, 740);
});

interface Share {
  id: string;
  etag: string;
  subject: string;
  audience?: "members";
  role: string;
}

/** A household with Anna, Bert and a guest, a calendar "Club", and an event in it. */
function household(more: Partial<Calendar> = {}) {
  const fake = new Fake();
  fake.calendars.push(place(club, "added", "Club", "red", more));
  fake.members = [
    { id: fake.accountId, display_name: "Me", role: "member" },
    { id: ANNA, display_name: "Anna", role: "member" },
    { id: BERT, display_name: "Bert", role: "member" },
    { id: GUEST, display_name: "Gita", role: "guest" },
  ];
  fake.days = [
    occurrence("Chess", "2027-03-17T19:00:00", "2027-03-17T21:00:00", {
      calendar: club,
    }),
  ];
  fake.event = (path, init) =>
    path.startsWith(events) && !init?.method
      ? Response.json({
          etag: '"now"',
          has_reminder: false,
          event: {
            title: "Chess",
            start: { date_time: "2027-03-17T19:00:00", time_zone: "UTC" },
            end: { date_time: "2027-03-17T21:00:00", time_zone: "UTC" },
            repeat: { frequency: "weekly", interval: 1, weekdays: null },
            location: "Library",
            notes: "Bring a board",
          },
        })
      : undefined;
  return fake;
}
const of = (owner: string, more: Partial<Calendar> = {}) =>
  household({ owner, seen_by: "people", ...more });

/** Lets the core keep shares of Club. */
function shares(fake: Fake, start: Share[] = []) {
  let kept = start;
  const made: Record<string, unknown>[] = [];
  const listed = (share: Share) => ({
    ...share,
    object: { id: club, type: "calendar/added", title: "Club" },
    expires_at: null,
    created_at: "2027-03-01T10:00:00Z",
    created_by: fake.accountId,
  });
  fake.core = (path, init) => {
    if (path === "/api/v1/authz/check") return Response.json({ allowed: true });
    if (!path.startsWith("/api/v1/shares")) return undefined;
    if (!init?.method || init.method === "GET")
      return Response.json({ items: kept.map(listed), next_cursor: null });
    if (init.method === "DELETE") {
      kept = kept.filter((share) => !path.includes(share.id));
      return new Response(null, { status: 204 });
    }
    const body = JSON.parse(init.body as string) as Omit<Share, "id" | "etag">;
    made.push({ method: init.method, ...body });
    if (init.method === "PATCH") {
      kept = kept.map((share) =>
        path.includes(share.id) ? { ...share, ...body, etag: '"2"' } : share,
      );
      return Response.json(listed(there(kept[0])), {
        headers: { etag: '"2"' },
      });
    }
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

/** What has to be there. */
function there<T>(found: T | null | undefined): T {
  if (!found) throw new Error("Not there");
  return found;
}
type View = ReturnType<Fake["open"]>;
async function pick(view: View, menu: string, name: string) {
  await fireEvent.click(await view.findByRole("button", { name: menu }));
  await fireEvent.click(await view.findByRole("menuitem", { name }));
}
/** What the menu `name` offers, once it offers `last`: that may wait for an answer of the server. */
const offered = async (view: View, name: string, last?: string) => {
  const button = await view.findByRole("button", { name });
  await fireEvent.click(button);
  if (last) await view.findByRole("menuitem", { name: last });
  const names = view
    .getAllByRole("menuitem")
    .map((item) => item.textContent.trim());
  await userEvent.keyboard("{Escape}");
  return names;
};

async function openPanel(fake: Fake) {
  const view = fake.open();
  await pick(view, "More for Club", "Share calendar");
  const dialog = await view.findByRole("dialog");
  const within_ = within(dialog);
  const press = async (name: string) =>
    fireEvent.click(await within_.findByRole("button", { name }));
  const choose = async (list: string, name: string) => {
    await fireEvent.click(await within_.findByRole("combobox", { name: list }));
    await fireEvent.click(await view.findByRole("option", { name }));
  };
  return { view, dialog, within: within_, press, choose };
}

test("names who gains sight and how many events", async () => {
  const fake = household({ events: 1212 });
  const made = shares(fake);
  const { dialog, view, press, choose } = await openPanel(fake);
  await choose("Share with", "Anna");
  await press("Share");
  expect(dialog.textContent).toContain(
    "Anna will see all 1,212 events in “Club”, also those marked private.",
  );
  expect(await axeViolations(view.container)).toEqual([]);
  await press("Cancel");

  await choose("Share with", "Everyone in the household");
  await press("Share");
  expect(dialog.textContent).toContain(
    "Everyone in your household except guests will see all 1,212 events in “Club”, also those marked private, and people who join later too.",
  );
  await press("Cancel");
  expect(made).toEqual([]);
});

test("counts again when the panel opens", async () => {
  const fake = household({ events: 1 });
  shares(fake);
  const view = fake.open();
  await view.findByRole("button", { name: "More for Club" });
  // Someone who can change it adds events while this page is open.
  fake.calendars = fake.calendars.map((one) => ({ ...one, events: 5 }));
  await pick(view, "More for Club", "Share calendar");
  const dialog = await view.findByRole("dialog");
  await fireEvent.click(
    await within(dialog).findByRole("combobox", { name: "Share with" }),
  );
  await fireEvent.click(await view.findByRole("option", { name: "Bert" }));
  await fireEvent.click(within(dialog).getByRole("button", { name: "Share" }));
  await waitFor(() => {
    expect(dialog.textContent).toContain("Bert will see all 5 events");
  });
});

test("shares with a chosen person and the household", async () => {
  const fake = household({ events: 3 });
  const made = shares(fake);
  const { view, press, choose, within } = await openPanel(fake);
  await choose("Share with", "Anna");
  await choose("Access", "Can change");
  await press("Share");
  await within.findByText(/Anna will see and can change all 3 events/);
  await press("Share");
  await waitFor(() => {
    expect(made).toHaveLength(1);
  });
  await within.findByRole("combobox", { name: "Access for Anna" });
  await choose("Share with", "Everyone in the household");
  await choose("Access", "Can see");
  await press("Share");
  await within.findByText(/people who join later too/);
  await press("Share");
  await waitFor(() => {
    expect(made).toHaveLength(2);
  });
  expect(made).toMatchObject([
    { subject: ANNA, role: "editor" },
    { role: "viewer", audience: "members" },
  ]);

  // The page says at once who sees it now.
  fake.calendars = fake.calendars.map((one) =>
    one.id === club ? { ...one, seen_by: "household" } : one,
  );
  await press("Done");
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
  });
  const form = await newEvent(view);
  await fireEvent.click(view.getByRole("radio", { name: "Club" }));
  await waitFor(() => {
    expect(form.textContent).toContain(
      "Everyone in your household except guests can see this event.",
    );
  });
});

test("shows a guest who has a share and ends it", async () => {
  const fake = household();
  shares(fake, [
    { id: "stube:core:share:g", etag: '"1"', subject: GUEST, role: "viewer" },
  ]);
  const { dialog, within, press } = await openPanel(fake);
  await within.findByText("Guest, can’t see this now");
  await press("Remove access for Gita");
  expect(dialog.textContent).toContain("Stop sharing with Gita?");
  await press("Stop sharing");
  await waitFor(() => {
    expect(within.queryByText("Guest, can’t see this now")).toBeNull();
  });
  expect(fake.sent.at(-1)?.init.method).toBe("DELETE");
});

test("clears the calendar after its share ends", async () => {
  const fake = of(ANNA, { can_change: false });
  const view = fake.open();
  await view.findByRole("checkbox", { name: "Club" });
  await view.findByRole("button", { name: "Chess" });
  fake.calendars = fake.calendars.filter((one) => one.id !== club);
  fake.days = [];
  await action(view, "Refresh");
  await waitFor(() => {
    expect(view.queryByRole("checkbox", { name: "Club" })).toBeNull();
  });
  expect(view.container.textContent).not.toMatch(/Chess|Club|Anna/);
});

test("shows an event without Save when I can only see it", async () => {
  const fake = of(ANNA, { can_change: false });
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Chess" }));
  const heading = await view.findByRole("heading", { name: "Chess" });
  expect(document.activeElement).toBe(heading);
  const text = view.container.textContent;
  for (const shown of [
    "17 March 2027, 19:00",
    "Every week",
    "Library",
    "Bring a board",
  ])
    expect(text).toContain(shown);
  await waitFor(() => {
    expect(view.container.textContent).toContain(
      "You can see events in Club, but not change them. Ask Anna if you need to.",
    );
  });
  expect(view.queryByRole("textbox")).toBeNull();
  expect(
    view.getAllByRole("button").map((one) => one.textContent.trim()),
  ).toEqual(["Close"]);
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(view.getByRole("button", { name: "Close" }));
  await view.findByRole("grid");
  await waitFor(() => {
    expect(document.activeElement?.textContent.trim()).toBe("Chess");
  });
  expect(fake.sent).toEqual([]);
});

test("says that the owner can share it with more people", async () => {
  const fake = of(ANNA, { people: [ANNA, BERT, "stube:core:account:gone"] });
  const view = fake.open();
  const form = await newEvent(view);
  await fireEvent.click(view.getByRole("radio", { name: "Club" }));
  await waitFor(() => {
    expect(form.textContent).toContain(
      "You, Anna, Bert and 1 other person can see this event. Anna can share this calendar with more people.",
    );
  });
  await fireEvent.click(view.getByRole("radio", { name: "Private" }));
  expect(form.textContent).not.toContain("more people");
});

test("says it without names when they cannot be read", async () => {
  const fake = of(ANNA, { people: [ANNA, BERT] });
  fake.members = [];
  const view = fake.open();
  const form = await newEvent(view);
  await fireEvent.click(view.getByRole("radio", { name: "Club" }));
  expect(form.textContent).toContain(
    "You and 2 other people can see this event. Its owner can share this calendar with more people.",
  );
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  expect(await view.findByText("shared with you")).toBeTruthy();
});

test("shows an event that I can only see without the name of its owner", async () => {
  const fake = of(ANNA, { can_change: false });
  fake.members = [];
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Chess" }));
  await view.findByText(
    /but not change them\. Ask the person who shares it\.$/,
  );
  expect(view.container.textContent).not.toContain("else");
});

test("offers Rename and Delete only to the owner", async () => {
  const mine = household().open();
  expect(await offered(mine, "More for Club")).toEqual([
    "Share calendar",
    "Rename or change colour",
    "Recently deleted",
    "Save as a file",
    "Delete calendar",
  ]);
  cleanup();
  const annas = of(ANNA).open();
  expect(await offered(annas, "More for Club")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
  ]);
  expect(
    (await annas.findByText("from Anna")).closest("[data-calendar]"),
  ).toBeTruthy();
  cleanup();
  // Nobody can share, rename or delete one whose owner has left.
  const left = household({
    owner: undefined,
    seen_by: "people",
  } as never).open();
  expect(await offered(left, "More for Club")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
  ]);
});

/** Club without an owner, which this person can take over. */
const nobodys = (more: Partial<Calendar> = {}) =>
  household({
    owner: undefined,
    can_take_over: true,
    seen_by: "people",
    people: [BERT],
    ...more,
  } as never);
const TAKE = `POST /api/calendar/v1/calendars/${club.slice(-36)}/take-over`;
const sent = (fake: Fake) =>
  fake.sent.map(({ path, init }) => `${init.method ?? ""} ${path}`);

test("offers to take over a calendar without an owner", async () => {
  const fake = nobodys();
  fake.event = () => {
    fake.calendars = [
      ...fake.calendars.slice(0, -1),
      place(club, "added", "Club", "red", {
        seen_by: "people",
        people: [BERT],
      }),
    ];
    return Response.json(fake.calendars.at(-1));
  };
  const view = fake.open();
  const said = await view.findByText("its owner has left");
  expect(said.closest("[data-calendar]")?.textContent).toContain("Club");
  expect(await offered(view, "More for Club")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
    "Take over calendar",
  ]);
  await pick(view, "More for Club", "Take over calendar");
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("Take over “Club”?");
  expect(dialog.textContent).toContain(
    "Its owner has left. You become its owner, so you can share, rename and delete it. Nobody else gets or loses access.",
  );
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(fake.sent).toEqual([]);

  await pick(view, "More for Club", "Take over calendar");
  await fireEvent.click(
    view.getByRole("button", { name: "Take over calendar" }),
  );
  await waitFor(() => {
    expect(view.queryByText("its owner has left")).toBeNull();
  });
  expect(sent(fake)).toEqual([TAKE]);
  expect(await offered(view, "More for Club")).toEqual([
    "Share calendar",
    "Rename or change colour",
    "Recently deleted",
    "Save as a file",
    "Delete calendar",
  ]);
});

test("says that who could only see it can change it after taking it over", async () => {
  const view = nobodys({
    can_change: false,
    people: undefined,
  } as never).open();
  await pick(view, "More for Club", "Take over calendar");
  expect((await view.findByRole("dialog")).textContent).toContain(
    "You become its owner, so you can change its events, and share, rename and delete it.",
  );
});

test("does not offer it to who cannot take it over", async () => {
  const view = nobodys({ can_take_over: undefined } as never).open();
  await view.findByText("its owner has left");
  expect(await offered(view, "More for Club")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
  ]);
});

test.each([
  [409, "This calendar has an owner now."],
  [403, "You cannot take over “Club” now."],
  [404, "“Club” is not there any more."],
  [
    507,
    "You have added 20 calendars, which is the most that one person can add.",
  ],
])("says why it was not taken over: %i", async (status, words) => {
  const fake = nobodys();
  fake.event = () => Fake.problem(status, "Refused");
  const view = fake.open();
  await pick(view, "More for Club", "Take over calendar");
  await fireEvent.click(
    view.getByRole("button", { name: "Take over calendar" }),
  );
  await waitFor(() => {
    const alerts = view.getAllByRole("alert").map((one) => one.textContent);
    expect(alerts.join(" ")).toContain(words);
  });
  // The rest of the calendar stays.
  expect(view.container.textContent).toContain("Chess");
  expect(sent(fake)).toEqual([TAKE]);
});

/** A share that names this person or the household, as the core lists it for them. */
const received = (fake: Fake, subject: string, id: string) => ({
  id: `stube:core:share:${id}`,
  object: { id: club },
  subject: subject === "me" ? fake.accountId : subject,
  role: "viewer",
});
const HOUSE = "stube:core:household:00000000-0000-7000-8000-000000000002";

test("leaves a calendar that was shared by name", async () => {
  const fake = of(ANNA);
  let mine = [received(fake, "me", "1")];
  fake.core = (_, init) => {
    if (init?.method !== "DELETE")
      return Response.json({ items: mine, next_cursor: null });
    mine = [];
    fake.calendars = fake.calendars.filter((one) => one.id !== club);
    fake.days = [];
    return new Response(null, { status: 204 });
  };
  const view = fake.open();
  expect(await offered(view, "More for Club", "Leave calendar")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
    "Leave calendar",
  ]);
  await pick(view, "More for Club", "Leave calendar");
  const dialog = await view.findByRole("dialog");
  expect(dialog.textContent).toContain("Leave “Club”?");
  expect(dialog.textContent).toContain(
    "You no longer see “Club” and its events. Only Anna can share it with you again.",
  );
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(fake.sent).toEqual([]);

  await pick(view, "More for Club", "Leave calendar");
  await fireEvent.click(view.getByRole("button", { name: "Leave calendar" }));
  await waitFor(() => {
    expect(view.queryByRole("checkbox", { name: "Club" })).toBeNull();
  });
  expect(fake.sent.map(({ path, init }) => [init.method, path])).toEqual([
    ["DELETE", "/api/v1/shares/stube:core:share:1"],
  ]);
});

test("says that I still see a household calendar after I leave it", async () => {
  const fake = of(ANNA, { seen_by: "household" });
  fake.core = () =>
    Response.json({
      items: [received(fake, HOUSE, "h"), received(fake, "me", "1")],
      next_cursor: null,
    });
  const view = fake.open();
  expect(await offered(view, "More for Club", "Leave calendar")).toEqual([
    "Change colour for you",
    "Recently deleted",
    "Save as a file",
    "Leave calendar",
  ]);
  await pick(view, "More for Club", "Leave calendar");
  expect((await view.findByRole("dialog")).textContent).toContain(
    "This ends only the share with your name. You still see “Club”, because the whole household has it, but you may no longer be able to change it.",
  );
});

test("a calendar of the whole household is hidden and not left", async () => {
  const fake = of(ANNA, { seen_by: "household", can_change: false });
  // Nobody ends the share of the household but the owner.
  fake.core = () =>
    Response.json({ items: [received(fake, HOUSE, "h")], next_cursor: null });
  const view = fake.open();
  await pick(
    view,
    "More for Club",
    "Hide (you cannot leave a household calendar)",
  );
  const box = view.getByRole("checkbox", {
    name: "Club",
  }) as HTMLInputElement;
  expect(box.checked).toBe(false);
  expect(view.queryByRole("button", { name: "Chess" })).toBeNull();
  // Only their own choice is sent, and no share ends.
  await waitFor(() => {
    expect(fake.sent.map(({ path }) => path.split("/").at(-1))).toEqual([
      "display",
    ]);
  });
});

const menu = () => [
  ...document.querySelectorAll("[role=menu]:popover-open [role=menuitem]"),
];
const inMenu = async (target: Element) => {
  await userEvent.click(target, { button: "right" });
  const names = menu().map((item) =>
    item.textContent.replace(/\s+/g, " ").trim(),
  );
  await userEvent.keyboard("{Escape}");
  return names;
};

test("offers in a context menu only what I can do", async () => {
  const fake = of(ANNA, { can_change: false });
  fake.days.push(
    occurrence("Dentist", "2027-03-17T09:00:00", "2027-03-17T09:30:00", {
      id: "stube:calendar:event:" + id.replace(/0$/, "9"),
      calendar: own,
    }),
  );
  const view = fake.open();
  // Neither Move nor Delete where I can only see.
  expect(
    await inMenu(await view.findByRole("button", { name: "Chess" })),
  ).toEqual(["Open Enter"]);
  // Not Club, as the target of a move.
  expect(await inMenu(view.getByRole("button", { name: "Dentist" }))).toEqual([
    "Open Enter",
    "Move to Household",
    "Delete event",
  ]);
  const listed = view.container.querySelector(`[data-calendar="${club}"]`);
  expect(await inMenu(there(listed))).toEqual([
    "Change colour for you",
    "Save as a file",
  ]);
  const day = there(view.container.querySelector('[data-day="2027-03-18"]'));
  expect(await inMenu(day)).toEqual(["New event here"]);

  fake.calendars = fake.calendars.map((one) => ({ ...one, can_change: false }));
  await action(view, "Refresh");
  await waitFor(() => {
    expect(
      (view.getByRole("button", { name: "New event" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });
  expect(
    await inMenu(
      there(view.container.querySelector('[data-day="2027-03-18"]')),
    ),
  ).toEqual([]);
});

test("keeps what was typed when I cannot change the calendar any more", async () => {
  const fake = of(ANNA);
  const view = fake.open();
  await fireEvent.click(await view.findByRole("button", { name: "Chess" }));
  await edit(view);
  const title = await view.findByLabelText("Title");
  await fireEvent.input(title, { target: { value: "Chess night" } });
  fake.event = () => Fake.problem(403, "Forbidden");
  fake.calendars = fake.calendars.map((one) => ({
    ...one,
    can_change: one.id !== club,
  }));
  await fireEvent.click(view.getByRole("button", { name: "Save" }));
  await view.findByText(
    "You cannot change events in Club any more, so nothing was saved.",
  );
  expect((title as HTMLInputElement).value).toBe("Chess night");
});

test("a menu says that I cannot change the calendar any more", async () => {
  const fake = of(ANNA);
  const view = fake.open();
  const chess = await view.findByRole("button", { name: "Chess" });
  const read = fake.event;
  fake.event = (path, init) =>
    init?.method ? Fake.problem(403, "Forbidden") : read(path, init);
  fake.calendars = fake.calendars.map((one) => ({
    ...one,
    can_change: one.id !== club,
  }));
  await userEvent.click(chess, { button: "right" });
  const entry = menu().find(
    (item) => item.textContent.trim() === "Delete event",
  );
  await userEvent.click(there(entry));
  await userEvent.click(
    await view.findByRole("button", { name: "Delete event" }),
  );
  await view.findByText(
    "You cannot change events in Club any more, so nothing was done.",
  );
  expect(view.getByRole("button", { name: "Chess" })).toBeTruthy();
});
