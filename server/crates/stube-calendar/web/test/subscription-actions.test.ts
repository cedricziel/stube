import type { BoundFunctions, queries } from "@testing-library/dom";
import { cleanup, fireEvent, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { axeViolations } from "../../../../../web/packages/ui/test/axe.ts";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import type { Calendar } from "../src/api.ts";
import { loadTexts } from "../src/texts/index.ts";
import { calendar, club, Fake, own, place, occurrence } from "./fake.ts";

type Subscription = NonNullable<Calendar["subscription"]>;

const yesterday = () => new Date(2027, 2, 16, 14, 7).toISOString();
const today = () => new Date(2027, 2, 17, 10, 0).toISOString();
const sub = (more: Partial<Subscription> = {}): Subscription => ({
  state: "current",
  refreshed_at: yesterday(),
  ...more,
});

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

const nativeTimeout = window.setTimeout.bind(window);
const nextTask = () =>
  new Promise<void>((resolve) => {
    nativeTimeout(resolve, 0);
  });

async function flush(ms = 0) {
  await vi.advanceTimersByTimeAsync(ms);
  for (let round = 0; round < 5; round++) {
    for (let n = 0; n < 20; n++) {
      await Promise.resolve();
      await tick();
    }
    await nextTask();
    await vi.advanceTimersByTimeAsync(0);
    await tick();
  }
}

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

test("refreshes on request and shows the result", async () => {
  const fake = household(school());
  const updated = school({
    subscription: sub({ refreshed_at: today() }),
  });
  let refreshed = false;
  let post: RequestInit | undefined;
  fake.calendarList = () => {
    const items = refreshed
      ? [place(own, "private", "Private", "teal"), updated]
      : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
      init?.method === "POST"
    ) {
      post = init;
      refreshed = true;
      fake.days = [
        occurrence(
          "School trip",
          "2027-03-17T11:00:00",
          "2027-03-17T12:00:00",
          {
            id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
            calendar: club,
          },
        ),
      ];
      return Response.json(school(), { status: 202 });
    }
    return undefined;
  };
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await waitFor(() => {
    expect(post?.method).toBe("POST");
    expect(row(panel).textContent).toContain("Last refreshed today at 10:00");
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain("“School” was updated.");
  });
  expect(view.queryByRole("status")).toBeNull();
  expect(new Headers(post?.headers).get("Idempotency-Key")).toBeTruthy();
  await fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await view.findByRole("button", { name: /School trip/ });
  expect(await axeViolations(view.container)).toEqual([]);
});

test("says when to ask again", async () => {
  const fake = household(school());
  let lists = 0;
  fake.calendarList = () => {
    lists++;
    return Response.json({
      items: fake.calendars.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          {
            status: 429,
            headers: {
              "Content-Type": "application/problem+json",
              "Retry-After": "125",
            },
          },
        )
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  const before = lists;
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await waitFor(() => {
    const alerts = view.getAllByRole("alert").map((alert) => alert.textContent);
    expect(alerts).toContain(
      "You asked Stube to read calendars too often. You can ask again in 3 minutes.",
    );
  });
  expect(lists).toBe(before);
  expect(row(panel).textContent).toContain("Last refreshed yesterday at 14:07");
});

test("shows that it is refreshing and offers Refresh now once", async () => {
  const fake = household(school());
  const updated = school({
    subscription: sub({ refreshed_at: today(), server: "example.org" }),
  });
  let lists = 0;
  let refreshed = false;
  fake.calendarList = () => {
    lists++;
    const items =
      refreshed && lists >= 3
        ? [place(own, "private", "Private", "teal"), updated]
        : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? (() => {
          refreshed = true;
          return Response.json(school(), { status: 202 });
        })()
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  expect(row(panel).textContent).toContain("Refreshing…");
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("Stube is reading “School”.");
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  expect(
    view.getAllByRole("menuitem").map((item) => item.textContent.trim()),
  ).not.toContain("Refresh now");
  await fireEvent.keyDown(view.getByRole("menu"), { key: "Escape" });
  const early = lists;
  await flush(1_999);
  expect(lists).toBe(early);
  expect(row(panel).textContent).toContain("Refreshing…");
  await flush(1);
  await flush();
  expect(row(panel).textContent).not.toContain("Refreshing…");
  expect(row(panel).textContent).toContain("Last refreshed today at 10:00");
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("“School” was updated.");
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  expect(
    view.getAllByRole("menuitem").map((item) => item.textContent.trim()),
  ).toContain("Refresh now");
});

test("reloads events while another dialog is open", async () => {
  await page.viewport(1100, 800);
  const fake = household(school());
  const updated = school({ subscription: sub({ refreshed_at: today() }) });
  let lists = 0;
  let refreshed = false;
  fake.calendarList = () => {
    lists++;
    const items =
      refreshed && lists >= 3
        ? [place(own, "private", "Private", "teal"), updated]
        : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
      init?.method === "POST"
    ) {
      refreshed = true;
      fake.days = [
        occurrence(
          "School trip",
          "2027-03-17T11:00:00",
          "2027-03-17T12:00:00",
          {
            id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
            calendar: club,
          },
        ),
      ];
      return Response.json(school(), { status: 202 });
    }
    return undefined;
  };
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  const more = () => {
    const button = view.getAllByRole("button", { name: "More for School" })[0];
    if (!button) throw new Error("Missing More for School");
    return button;
  };
  await fireEvent.click(more());
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  await fireEvent.click(more());
  await fireEvent.click(
    view.getByRole("menuitem", { name: "Rename or change colour" }),
  );
  expect(
    view.getByRole("dialog", { name: "Change “School”" }),
  ).toBeTruthy();
  await flush(2_000);
  await fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await flush();
  expect(
    view.getByRole("button", { name: /School trip/ }),
  ).toBeTruthy();
});

test("keeps following after a failed poll", async () => {
  const fake = household(school());
  const updated = school({ subscription: sub({ refreshed_at: today() }) });
  let lists = 0;
  let refreshed = false;
  fake.calendarList = () => {
    lists++;
    if (refreshed && lists === 2) throw new TypeError("Failed to fetch");
    const items =
      refreshed && lists >= 3
        ? [place(own, "private", "Private", "teal"), updated]
        : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? (() => {
          refreshed = true;
          return Response.json(school(), { status: 202 });
        })()
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  await flush(2_000);
  await flush();
  expect(row(panel).textContent).toContain("Last refreshed today at 10:00");
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("“School” was updated.");
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).not.toContain(
    "Could not load the calendars while waiting for the new events.",
  );
});

test("stops asking after 30 seconds", async () => {
  const fake = household(school());
  let lists = 0;
  fake.calendarList = () => {
    lists++;
    return Response.json({
      items: fake.calendars.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? Response.json(school(), { status: 202 })
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  await flush(30_000);
  const stopped = lists;
  await flush(10_000);
  expect(lists).toBe(stopped);
  expect(stopped).toBeGreaterThan(1);
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("Nothing new from “School” so far.");
});

test("keeps following when the panel closes and reloads events", async () => {
  const fake = household(school());
  const updated = school({ subscription: sub({ refreshed_at: today() }) });
  let lists = 0;
  let refreshed = false;
  fake.calendarList = () => {
    lists++;
    const items =
      refreshed && lists >= 3
        ? [place(own, "private", "Private", "teal"), updated]
        : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
      init?.method === "POST"
    ) {
      refreshed = true;
      fake.days = [
        occurrence(
          "School trip",
          "2027-03-17T11:00:00",
          "2027-03-17T12:00:00",
          {
            id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
            calendar: club,
          },
        ),
      ];
      return Response.json(school(), { status: 202 });
    }
    return undefined;
  };
  const view = fake.open();
  const panel = await list(view);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  const beforeClose = lists;
  await fireEvent.click(panel.getByRole("button", { name: "Close" }));
  await flush(2_000);
  await flush();
  expect(lists).toBeGreaterThan(beforeClose);
  expect(view.queryByRole("button", { name: /School trip/ })).toBeTruthy();
  expect(
    view.getAllByRole("alert").map((alert) => alert.textContent),
  ).toContain("“School” was updated.");
});

test("stops asking when the page closes", async () => {
  const fake = household(school());
  let lists = 0;
  fake.calendarList = () => {
    lists++;
    return Response.json({
      items: fake.calendars.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/refresh` &&
    init?.method === "POST"
      ? Response.json(school(), { status: 202 })
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "Refresh now" }));
  await flush();
  await flush(1_000);
  cleanup();
  const stopped = lists;
  await flush(10_000);
  expect(lists).toBe(stopped);
});

test("asks for a new address when it is needed", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  const names = view
    .getAllByRole("menuitem")
    .map((item) => item.textContent.trim());
  expect(names).toContain("New address");
  expect(names).not.toContain("Refresh now");
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog", {
    name: "New address for “School”",
  });
  expect(within(dialog).getByLabelText("Address")).toBeTruthy();
  expect(dialog.textContent).toContain(
    "The name, colour and shares stay. Stube stops reading the old address and reads the new one. Until the first good read, the old events stay; after it, they are those of the new address.",
  );
  expect(await axeViolations(view.container)).toEqual([]);
});

test("keeps the old one when the new one is wrong", async () => {
  const fake = household(
    school({
      subscription: sub({
        server: "example.org",
        state: "failing",
        problem: "sealed",
        refreshed_at: yesterday(),
      }),
    }),
  );
  const sent = "https://school.example/calendar.ics";
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
    init?.method === "PUT"
      ? Response.json(
          {
            title: "Check the entry",
            errors: [
              {
                pointer: "/address",
                detail: "The server does not accept this address.",
              },
            ],
          },
          {
            status: 400,
            headers: { "Content-Type": "application/problem+json" },
          },
        )
      : undefined;
  const view = fake.open();
  let panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: sent },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  const field = within(dialog).getByLabelText("Address");
  await waitFor(() => {
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(field);
  });
  expect(
    within(dialog).getByText(
      "Give the HTTPS address of a public calendar. It must not need a user name or password, and it must not be in the home network.",
    ),
  ).toBeTruthy();
  expect(dialog.textContent).not.toContain(sent);
  expect(
    within(dialog).getByLabelText<HTMLInputElement>("Address").value,
  ).toBe(sent);
  expect(await axeViolations(view.container)).toEqual([]);
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  panel = await list(view);
  expect(row(panel).textContent).toContain("example.org");
  expect(row(panel).textContent).toContain("Last refreshed yesterday at 14:07");
});

test("says that a feed can lead to another server", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  const field = within(dialog).getByLabelText<HTMLInputElement>("Address");
  expect(field.getAttribute("autocomplete")).toBe("off");
  expect(field.getAttribute("autocapitalize")).toBe("off");
  expect(field.getAttribute("spellcheck")).toBe("false");
  const note = within(dialog).getByText(
    "The server can pass Stube on to another public server. Each of them learns your home's internet address.",
  );
  const described = field.getAttribute("aria-describedby") ?? "";
  expect(described.split(/\s+/)).toContain(note.id);
});

test("forgets the address when it closes", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const view = fake.open();
  const open = async () => {
    const panel = await list(view);
    await fireEvent.click(
      panel.getByRole("button", { name: "More for School" }),
    );
    await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
    return view.findByRole("dialog");
  };
  const secret =
    "https://secret.example/private-calendar-feed?token=very-secret";
  let dialog = await open();
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: secret },
  });
  await fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.container.textContent).not.toContain(secret);
  expect(location.href).not.toContain("secret.example");
  expect(localStorage.getItem(secret)).toBeNull();
  for (const storage of [localStorage, sessionStorage])
    for (let n = 0; n < storage.length; n++) {
      const key = storage.key(n) ?? "";
      expect(key).not.toContain("secret.example");
      expect(storage.getItem(key)).not.toContain("secret.example");
    }

  dialog = await open();
  expect(
    within(dialog).getByLabelText<HTMLInputElement>("Address").value,
  ).toBe("");
});

test("keeps the address when the limit is reached", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const sent = "https://school.example/calendar.ics";
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
    init?.method === "PUT"
      ? Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          {
            status: 429,
            headers: {
              "Content-Type": "application/problem+json",
              "Retry-After": "90",
            },
          },
        )
      : undefined;
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  const field = within(dialog).getByLabelText("Address");
  await fireEvent.input(field, { target: { value: sent } });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  expect((await within(dialog).findByRole("alert")).textContent).toBe(
    "You asked Stube to read calendars too often. You can ask again in 2 minutes.",
  );
  expect((field as HTMLInputElement).value).toBe(sent);
  expect(view.queryByRole("dialog")).toBeTruthy();
});

test("keeps the same request after a lost answer and a limit", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const sent = "https://school.example/calendar.ics";
  let attempt = 0;
  fake.event = (path, init) => {
    if (
      path !== `/api/calendar/v1/calendars/${club.slice(-36)}/address` ||
      init?.method !== "PUT"
    )
      return undefined;
    attempt++;
    if (attempt === 1) throw new TypeError("Failed to fetch");
    if (attempt === 2)
      return Response.json(
        {
          type: "urn:stube:problem:rate-limited",
          title: "Too many requests",
          status: 429,
        },
        {
          status: 429,
          headers: {
            "Content-Type": "application/problem+json",
            "Retry-After": "90",
          },
        },
      );
    fake.calendars = fake.calendars.map((one) =>
      one.id === club
        ? school({
            subscription: sub({
              state: "waiting",
              refreshed_at: yesterday(),
              server: "school.example",
            }),
          })
        : one,
    );
    return Response.json(school(), { status: 200 });
  };
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  const field = within(dialog).getByLabelText("Address");
  await fireEvent.input(field, { target: { value: sent } });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await within(dialog).findByText(/it is changed only once/);
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Try again" }),
  );
  await waitFor(() => {
    expect(within(dialog).getByRole("alert").textContent).toBe(
      "You asked Stube to read calendars too often. You can ask again in 2 minutes.",
    );
  });
  expect((field as HTMLInputElement).value).toBe(sent);
  expect(
    within(dialog).getByRole("button", { name: "Try again" }),
  ).toBeTruthy();
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Try again" }),
  );
  await waitFor(() => {
    expect(attempt).toBe(3);
  });
  const puts = fake.sent.filter(({ init }) => init.method === "PUT");
  expect(puts).toHaveLength(3);
  expect(fake.bodies).toEqual([
    { address: sent },
    { address: sent },
    { address: sent },
  ]);
  const keys = puts.map(({ init }) =>
    new Headers(init.headers).get("Idempotency-Key"),
  );
  expect(keys[1]).toBe(keys[0]);
  expect(keys[2]).toBe(keys[0]);
});

test("repeats the same request after a lost connection", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const sent = "https://school.example/calendar.ics";
  let attempt = 0;
  fake.event = (path, init) => {
    if (
      path !== `/api/calendar/v1/calendars/${club.slice(-36)}/address` ||
      init?.method !== "PUT"
    )
      return undefined;
    attempt++;
    if (attempt === 1) throw new TypeError("Failed to fetch");
    fake.calendars = fake.calendars.map((one) =>
      one.id === club
        ? school({
            subscription: sub({
              state: "waiting",
              refreshed_at: yesterday(),
              server: "school.example",
            }),
          })
        : one,
    );
    return Response.json(school(), { status: 200 });
  };
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  const field = within(dialog).getByLabelText("Address");
  await fireEvent.input(field, { target: { value: sent } });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await within(dialog).findByText(/it is changed only once/);
  expect(field.closest("fieldset")?.disabled).toBe(true);
  expect((field as HTMLInputElement).value).toBe(sent);
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Try again" }),
  );
  await flush();
  expect(attempt).toBe(2);
  const puts = fake.sent.filter(({ init }) => init.method === "PUT");
  expect(puts).toHaveLength(2);
  expect(fake.bodies[0]).toEqual({ address: sent });
  expect(fake.bodies[1]).toEqual({ address: sent });
  expect(new Headers(puts[1]?.init.headers).get("Idempotency-Key")).toBe(
    new Headers(puts[0]?.init.headers).get("Idempotency-Key"),
  );
});

test("shows what a new address read stored", async () => {
  const fake = household(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const fetched = school({
    subscription: sub({
      state: "current",
      refreshed_at: today(),
      server: "school.example",
    }),
  });
  let changed = false;
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
      init?.method === "PUT"
    ) {
      changed = true;
      fake.days = [
        occurrence(
          "School trip",
          "2027-03-17T11:00:00",
          "2027-03-17T12:00:00",
          {
            id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
            calendar: club,
          },
        ),
      ];
      return Response.json(school(), { status: 200 });
    }
    return undefined;
  };
  fake.calendarList = () => {
    const items = changed
      ? [place(own, "private", "Private", "teal"), fetched]
      : fake.calendars;
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  const view = fake.open();
  const panel = await list(view);
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://school.example/calendar.ics" },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await waitFor(() => {
    expect(
      view.getAllByRole("alert").map((alert) => alert.textContent),
    ).toContain("“School” was updated.");
  });
  await view.findByRole("button", { name: /School trip/ });
  const updated = await list(view);
  expect(row(updated).textContent).toContain("school.example");
  expect(row(updated).textContent).toContain("Last refreshed today at 10:00");
  await fireEvent.click(
    updated.getByRole("button", { name: "More for School" }),
  );
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const again = await view.findByRole("dialog");
  expect(
    within(again).getByLabelText<HTMLInputElement>("Address").value,
  ).toBe("");
});

test("says a refused address in the page's language", async () => {
  const cases = [
    {
      locale: "en-GB",
      words:
        "Give the HTTPS address of a public calendar. It must not need a user name or password, and it must not be in the home network.",
    },
    {
      locale: "de-DE",
      words:
        "Gib die HTTPS-Adresse eines öffentlichen Kalenders ein. Sie darf keinen Benutzernamen und kein Passwort brauchen und nicht im Heimnetz liegen.",
    },
    {
      locale: "de-x-formal",
      words:
        "Geben Sie die HTTPS-Adresse eines öffentlichen Kalenders ein. Sie darf keinen Benutzernamen und kein Passwort brauchen und nicht im Heimnetz liegen.",
    },
  ];
  for (const { locale, words } of cases) {
    await loadTexts(locale);
    const fake = household(
      school({
        subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
      }),
    );
    const sent = "https://secret.example/private-feed";
    fake.event = (path, init) =>
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
      init?.method === "PUT"
        ? Response.json(
            {
              title: "Check the entry",
              errors: [
                { pointer: "/address", detail: `Refused ${sent}` },
              ],
            },
            {
              status: 400,
              headers: { "Content-Type": "application/problem+json" },
            },
          )
        : undefined;
    const view = fake.open(locale);
    const panel = await list(view, locale.startsWith("de") ? "Kalender" : "Calendars");
    const more = locale.startsWith("de")
      ? "Mehr zu School"
      : "More for School";
    await fireEvent.click(panel.getByRole("button", { name: more }));
    await fireEvent.click(
      view.getByRole("menuitem", {
        name: locale.startsWith("de") ? "Neue Adresse" : "New address",
      }),
    );
    const dialog = await view.findByRole("dialog");
    const field = within(dialog).getByLabelText(
      locale.startsWith("de") ? "Adresse" : "Address",
    );
    await fireEvent.input(field, { target: { value: sent } });
    await fireEvent.click(
      within(dialog).getByRole("button", {
        name: locale.startsWith("de") ? "Adresse ändern" : "Change address",
      }),
    );
    await waitFor(() => {
      expect(field.getAttribute("aria-invalid")).toBe("true");
    });
    expect(within(dialog).getByText(words)).toBeTruthy();
    expect(dialog.textContent).not.toContain("Refused ");
    expect(dialog.textContent).not.toContain(sent);
    await waitFor(() => {
      expect(document.activeElement).toBe(field);
    });
    cleanup();
    await loadTexts("en");
  }
});

class Gate extends Fake {
  gate: (path: string, init?: RequestInit) => Promise<unknown> | undefined = () =>
    undefined;
  override host(locale: string, route = "/") {
    const ctx = super.host(locale, route);
    const inner = ctx.api.fetch.bind(ctx.api);
    Object.defineProperty(ctx.api, "fetch", {
      value: async (path: string, init?: RequestInit) => {
        const held = this.gate(path, init);
        const answer = await inner(path, init);
        await held;
        return answer;
      },
    });
    return ctx;
  }
}

function gated(...more: Calendar[]) {
  const fake = new Gate();
  fake.calendars = [place(own, "private", "Private", "teal"), ...more];
  fake.event = (path, init) => {
    const match = /calendars\/(.{36})\/refresh$/.exec(path);
    if (match && init?.method === "POST")
      return Response.json(
        fake.calendars.find((one) => one.id.endsWith(match[1] ?? "")),
        { status: 202 },
      );
    if (init?.method === "DELETE") {
      fake.calendars = fake.calendars.filter(
        (one) => !path.endsWith(one.id.slice(-36)),
      );
      return new Response(null, { status: 204 });
    }
    return undefined;
  };
  return fake;
}

const stored = (fake: Fake, id = club) => {
  fake.calendars = fake.calendars.map((one) =>
    one.id === id
      ? { ...one, subscription: sub({ refreshed_at: today() }) }
      : one,
  );
};

const moreAt = (view: ReturnType<Fake["open"]>, name: string) => {
  const button = view.getAllByRole("button", { name: `More for ${name}` })[0];
  if (!button) throw new Error(`Missing More for ${name}`);
  return button;
};

async function pressItem(
  view: ReturnType<Fake["open"]>,
  item: string,
  name = "School",
) {
  await fireEvent.click(moreAt(view, name));
  await fireEvent.click(view.getByRole("menuitem", { name: item }));
}

async function startWide(fake: Fake) {
  await page.viewport(1100, 800);
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  await tick();
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  return view;
}

test("does not let an old events read overwrite a newer month", async () => {
  const fake = gated(school());
  fake.days = [
    occurrence("March trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
    }),
    occurrence("April trip", "2027-04-17T11:00:00", "2027-04-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21",
      calendar: club,
    }),
  ];
  const view = await startWide(fake);
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await pressItem(view, "Refresh now");
  await flush();
  stored(fake);
  fake.gate = (path) =>
    path.includes("/occurrences") && path.includes("from=2027-03-01")
      ? held
      : undefined;
  await flush(2_000);
  fake.gate = () => undefined;
  await fireEvent.click(view.getByRole("button", { name: /Next month/ }));
  await flush();
  expect(view.container.textContent).toContain("April trip");
  release();
  await flush();
  await flush();
  expect(view.container.textContent).toContain("April trip");
});

test("keeps typed event when a poll is signed out", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  await fireEvent.click(view.getByRole("button", { name: "New event" }));
  await flush();
  await fireEvent.input(view.getByLabelText("Title"), {
    target: { value: "Typed words" },
  });
  fake.calendarList = () => Fake.problem(401, "Signed out");
  await flush(2_000);
  await flush();
  expect((view.getByLabelText("Title") as HTMLInputElement).value).toBe(
    "Typed words",
  );
  expect(view.queryByRole("form", { name: "New event" })).toBeTruthy();
  expect(view.container.textContent).not.toContain("Refreshing…");
});

test("keeps typed address when a poll is signed out", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  await pressItem(view, "New address");
  await fireEvent.input(view.getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  fake.calendarList = () => Fake.problem(401, "Signed out");
  await flush(2_000);
  await flush();
  expect((view.getByLabelText("Address") as HTMLInputElement).value).toBe(
    "https://a.example/x",
  );
  expect(view.queryByRole("dialog")).toBeTruthy();
  expect(view.container.textContent).not.toContain("Refreshing…");
});

test("says a read failed when no poll succeeded", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  fake.calendarList = () => {
    throw new TypeError("Failed to fetch");
  };
  await flush();
  for (let n = 0; n < 17; n++) await flush(2_000);
  const shown = view.getAllByRole("alert").map((alert) => alert.textContent);
  expect(shown).not.toContain("Nothing new from “School” so far.");
  expect(shown).toContain(
    "Could not load the calendars while waiting for the new events.",
  );
});

test("ends a hanging poll with the 30 seconds", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  fake.hold = new Promise<void>(() => undefined);
  for (let n = 0; n < 15; n++) await flush(2_000);
  await flush(1_500);
  expect(view.container.textContent).not.toContain("Refreshing…");
});

test("says when to ask again when restoring hits the limit", async () => {
  await page.viewport(1100, 800);
  const fake = gated(
    place(calendar, "shared", "Household", "blue"),
    place(club.replace(/2$/, "3"), "added", "School", "pink"),
  );
  fake.deleted = [
    school({ restorable_until: "2027-04-01T00:00:00Z" }),
  ];
  fake.event = (path) =>
    path.endsWith("/restore")
      ? Response.json(
          {
            type: "urn:stube:problem:rate-limited",
            title: "Too many requests",
            status: 429,
          },
          {
            status: 429,
            headers: {
              "Content-Type": "application/problem+json",
              "Retry-After": "600",
            },
          },
        )
      : undefined;
  const view = fake.open();
  await view.findByRole("checkbox", { name: "School" });
  vi.useRealTimers();
  await fireEvent.click(view.getByRole("button", { name: "More actions" }));
  await fireEvent.click(
    view.getByRole("menuitem", { name: "Deleted calendars" }),
  );
  await fireEvent.click(await view.findByRole("button", { name: /Restore/ }));
  await waitFor(() => {
    const shown = view
      .getAllByRole("alert")
      .map((alert) => alert.textContent);
    expect(shown[0]).not.toContain("did not answer");
    expect(shown[0]).toContain("You can ask again in 10 minutes.");
  });
});

test("follows two calendars at once", async () => {
  const id2 = club.replace(/2$/, "3");
  const fake = gated(school(), school({}, id2, "Club"));
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  await pressItem(view, "Refresh now", "Club");
  await flush();
  expect(view.container.textContent.match(/Refreshing…/g)?.length).toBe(2);
  stored(fake, id2);
  await flush(2_000);
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "“Club” was updated.",
  );
  expect(view.container.textContent.match(/Refreshing…/g)?.length).toBe(1);
  stored(fake, club);
  await flush(2_000);
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "“School” was updated.",
  );
  expect(view.container.textContent).not.toContain("Refreshing…");
});

test("drops a late events read after access ended", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  await pressItem(view, "Refresh now");
  await flush();
  stored(fake);
  fake.days = [
    occurrence("Secret trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
    }),
  ];
  fake.gate = (path) => (path.includes("/occurrences") ? held : undefined);
  await flush(2_000);
  fake.gate = () => undefined;
  fake.denied = 403;
  document.dispatchEvent(new Event("visibilitychange"));
  await vi.waitFor(async () => {
    await flush();
    view.getByRole("button", { name: "Refresh" });
  });
  release();
  await flush();
  fake.hold = new Promise<void>(() => undefined);
  await fireEvent.click(view.getByRole("button", { name: "Refresh" }));
  await flush();
  expect(view.container.textContent).not.toContain("Secret trip");
});

test("shows the notice for a new address on the phone", async () => {
  await page.viewport(360, 740);
  const fake = gated(school());
  const base = fake.event;
  fake.event = (path, init) =>
    init?.method === "PUT"
      ? Response.json(fake.calendars[1])
      : base(path, init);
  const view = fake.open();
  await fireEvent.click(
    await view.findByRole("button", { name: "Calendars" }),
  );
  await view.findByRole("dialog");
  vi.useFakeTimers({
    toFake: ["Date", "setTimeout", "clearTimeout"],
    now: new Date("2027-03-17T10:00:00"),
  });
  await pressItem(view, "New address");
  await flush();
  await fireEvent.input(view.getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  await fireEvent.click(view.getByRole("button", { name: "Change address" }));
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "The address was changed. Stube is reading “School”.",
  );
  expect(view.queryByRole("dialog")).toBeNull();
});

test("says a refresh of a missing calendar is gone", async () => {
  const fake = gated(school());
  fake.event = () => Fake.problem(404, "Not found");
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "“School” is not there any more.",
  );
});

test.each([401, 403])(
  "clears the page when refresh is refused with %i",
  async (status) => {
    const fake = gated(school());
    fake.event = () => Fake.problem(status, "Refused");
    const view = await startWide(fake);
    await pressItem(view, "Refresh now");
    await flush();
    expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
    expect(view.container.textContent).toContain("Refused");
  },
);

test.each([401, 403, 404])(
  "stops polling when the list is refused with %i",
  async (status) => {
    const fake = gated(school());
    const view = await startWide(fake);
    let lists = 0;
    fake.calendarList = () => {
      lists++;
      return Fake.problem(status, "Refused");
    };
    await pressItem(view, "Refresh now");
    await flush();
    expect(lists).toBe(1);
    expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
    expect(view.container.textContent).toContain("Refused");
    await flush(6_000);
    expect(lists).toBe(1);
  },
);

test("keeps the key when a new address gets a server error", async () => {
  const fake = gated(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  const sent = "https://school.example/calendar.ics";
  let attempt = 0;
  fake.event = (path, init) => {
    if (
      path !== `/api/calendar/v1/calendars/${club.slice(-36)}/address` ||
      init?.method !== "PUT"
    )
      return undefined;
    attempt++;
    if (attempt === 1) return Fake.problem(503, "Unavailable");
    return Response.json(school(), { status: 200 });
  };
  const view = fake.open();
  await list(view);
  await pressItem(view, "New address");
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: sent },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await within(dialog).findByText(/it is changed only once/);
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Try again" }),
  );
  await waitFor(() => {
    expect(attempt).toBe(2);
  });
  const puts = fake.sent.filter(({ init }) => init.method === "PUT");
  expect(new Headers(puts[1]?.init.headers).get("Idempotency-Key")).toBe(
    new Headers(puts[0]?.init.headers).get("Idempotency-Key"),
  );
});

test("keeps the address form when signed out", async () => {
  const fake = gated(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
    init?.method === "PUT"
      ? Fake.problem(401, "Signed out")
      : undefined;
  const view = fake.open();
  await list(view);
  await pressItem(view, "New address");
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await within(dialog).findByText(/You are signed out/);
  expect(view.getByRole("dialog")).toBeTruthy();
  expect(
    within(dialog).getByLabelText<HTMLInputElement>("Address").value,
  ).toBe("https://a.example/x");
});

test("closes the address form when the calendar is gone", async () => {
  const fake = gated(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  fake.event = (path, init) =>
    path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
    init?.method === "PUT"
      ? Fake.problem(404, "Not found")
      : undefined;
  const view = fake.open();
  await list(view);
  await pressItem(view, "New address");
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await waitFor(() => {
    expect(view.queryByRole("dialog")).toBeNull();
    expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
      "“School” is not there any more.",
    );
  });
});

test("leaves an open address form alone during a background refresh", async () => {
  const fake = gated(
    school({
      subscription: sub({ state: "stopped", refreshed_at: yesterday() }),
    }),
  );
  let lists = 0;
  const inner = fake.calendarList;
  fake.calendarList = (path, init) => {
    lists++;
    return inner(path, init);
  };
  const view = fake.open();
  await list(view);
  await pressItem(view, "New address");
  const dialog = await view.findByRole("dialog");
  const field = within(dialog).getByLabelText<HTMLInputElement>("Address");
  await fireEvent.input(field, { target: { value: "https://a.example/x" } });
  const beforeLists = lists;
  const beforeAsked = fake.asked.length;
  document.dispatchEvent(new Event("visibilitychange"));
  await new Promise((resolve) => window.setTimeout(resolve, 20));
  expect(lists).toBe(beforeLists);
  expect(fake.asked.length).toBe(beforeAsked);
  expect(field.value).toBe("https://a.example/x");
  expect(view.getByRole("dialog")).toBeTruthy();
});


test("says a failed read could not be updated", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  const failed = school({
    subscription: sub({
      state: "failing",
      problem: "unreachable",
      refreshed_at: yesterday(),
      server: "example.org",
    }),
  });
  fake.calendarList = () =>
    Response.json({
      items: [place(own, "private", "Private", "teal"), failed].map(
        (one) => ({
          ...(one.kind === "added" ? { owner: fake.accountId } : {}),
          ...one,
          hidden: false,
        }),
      ),
    });
  await flush(2_000);
  await flush();
  const shown = view.getAllByRole("alert").map((alert) => alert.textContent);
  expect(shown).toContain("“School” could not be updated.");
  expect(shown).not.toContain("Nothing new from “School” so far.");
});

test("says a followed calendar that left the list is gone", async () => {
  const fake = gated(school());
  fake.days = [
    occurrence("School trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
    }),
  ];
  const view = await startWide(fake);
  await view.findByRole("button", { name: /School trip/ });
  await pressItem(view, "Refresh now");
  await flush();
  fake.calendarList = () =>
    Response.json({
      items: fake.calendars
        .filter((one) => one.id !== club)
        .map((one) => ({ ...one, hidden: false })),
    });
  fake.days = [];
  await flush(2_000);
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "“School” is not there any more.",
  );
  expect(view.container.textContent).not.toContain("Refreshing…");
  expect(view.queryByRole("button", { name: /School trip/ })).toBeNull();
});

test("clears the page when a poll is refused with 403 while a dialog is open", async () => {
  const fake = gated(school());
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  await pressItem(view, "New address");
  await flush();
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://a.example/x" },
  });
  fake.calendarList = () => Fake.problem(403, "Refused");
  await flush(2_000);
  await flush();
  expect(view.queryByRole("dialog")).toBeNull();
  expect(view.queryByRole("checkbox", { name: "School" })).toBeNull();
  expect(view.container.textContent).toContain("Refused");
});

test("replaces the follow of the same calendar", async () => {
  const fake = gated(school());
  const unchanged = school();
  const base = fake.event;
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
      init?.method === "PUT"
    ) {
      return Response.json(unchanged);
    }
    return base(path, init);
  };
  let lists = 0;
  fake.calendarList = () => {
    lists++;
    const items = [place(own, "private", "Private", "teal"), school()];
    return Response.json({
      items: items.map((one) => ({
        ...(one.kind === "added" ? { owner: fake.accountId } : {}),
        ...one,
        hidden: false,
      })),
    });
  };
  const view = await startWide(fake);
  await pressItem(view, "Refresh now");
  await flush();
  const beforeReplace = lists;
  await pressItem(view, "New address");
  await flush();
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://school.example/calendar.ics" },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await flush();
  for (let n = 0; n < 5 && lists === beforeReplace; n++) await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "The address was changed. Stube is reading “School”.",
  );
  expect(lists).toBeGreaterThan(beforeReplace);
  const steady = lists;
  await flush(2_000);
  await flush();
  expect(lists).toBe(steady + 1);
});

test("keeps the old events until the first good read of a new address", async () => {
  const fake = gated(school());
  fake.days = [
    occurrence("Old trip", "2027-03-17T11:00:00", "2027-03-17T12:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b20",
      calendar: club,
    }),
  ];
  const waiting = school({
    subscription: sub({
      state: "waiting",
      refreshed_at: yesterday(),
      server: "school.example",
    }),
  });
  const fetched = school({
    subscription: sub({
      state: "current",
      refreshed_at: today(),
      server: "school.example",
    }),
  });
  let stage = 0;
  const base = fake.event;
  fake.event = (path, init) => {
    if (
      path === `/api/calendar/v1/calendars/${club.slice(-36)}/address` &&
      init?.method === "PUT"
    ) {
      stage = 1;
      return Response.json(waiting);
    }
    return base(path, init);
  };
  fake.calendarList = () => {
    if (!stage) return undefined;
    const one = stage === 1 ? waiting : fetched;
    return Response.json({
      items: [place(own, "private", "Private", "teal"), one].map((item) => ({
        ...(item.kind === "added" ? { owner: fake.accountId } : {}),
        ...item,
        hidden: false,
      })),
    });
  };
  const view = await startWide(fake);
  await flush();
  expect(view.container.textContent).toContain("Old trip");
  await pressItem(view, "New address");
  await flush();
  const dialog = await view.findByRole("dialog");
  await fireEvent.input(within(dialog).getByLabelText("Address"), {
    target: { value: "https://school.example/calendar.ics" },
  });
  await fireEvent.click(
    within(dialog).getByRole("button", { name: "Change address" }),
  );
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "The address was changed. Stube is reading “School”.",
  );
  expect(view.container.textContent).toContain("Old trip");
  stage = 2;
  fake.days = [
    occurrence("New trip", "2027-03-17T13:00:00", "2027-03-17T14:00:00", {
      id: "stube:calendar:event:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b21",
      calendar: club,
    }),
  ];
  await flush(2_000);
  await flush();
  expect(view.getAllByRole("alert").map((alert) => alert.textContent)).toContain(
    "“School” was updated.",
  );
  expect(view.container.textContent).toContain("New trip");
  expect(view.container.textContent).not.toContain("Old trip");
});

test("speaks German for refreshing and a new address", async () => {
  await loadTexts("de");
  const fake = household(
    school({
      subscription: sub({
        state: "failing",
        problem: "unreachable",
        server: "example.org",
      }),
    }),
  );
  const view = fake.open("de-DE");
  const panel = await list(view, "Kalender");
  await fireEvent.click(panel.getByRole("button", { name: "Mehr zu School" }));
  const items = view
    .getAllByRole("menuitem")
    .map((item) => item.textContent.trim());
  expect(items).toContain("Jetzt aktualisieren");
  expect(items).toContain("Neue Adresse");
  await fireEvent.click(view.getByRole("menuitem", { name: "Neue Adresse" }));
  const address = await view.findByRole("dialog", {
    name: "Neue Adresse für „School“",
  });
  expect(address.textContent).toContain(
    "Name, Farbe und Freigaben bleiben. Stube liest die alte Adresse nicht mehr und liest die neue. Bis zum ersten erfolgreichen Lesen bleiben die alten Termine; danach sind es die der neuen Adresse.",
  );
  expect(address.textContent).toContain("Jeder davon erfährt");
  cleanup();

  await loadTexts("de-x-formal");
  const formal = household(
    school({
      subscription: sub({
        state: "stopped",
        refreshed_at: yesterday(),
        server: "example.org",
      }),
    }),
  );
  const formalView = formal.open("de-x-formal");
  const formalPanel = await list(formalView, "Kalender");
  await fireEvent.click(
    formalPanel.getByRole("button", { name: "Mehr zu School" }),
  );
  await fireEvent.click(
    formalView.getByRole("menuitem", { name: "Neue Adresse" }),
  );
  const formalAddress = await formalView.findByRole("dialog", {
    name: "Neue Adresse für „School“",
  });
  expect(formalAddress.textContent).toContain("Ihres Zuhauses");
  expect(formalAddress.textContent).toContain("Adresse ändern");
});

test("fits a new address form on a phone with large text", async () => {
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
  const panel = await list(view);
  largeText(2);
  await tick();
  await fireEvent.click(panel.getByRole("button", { name: "More for School" }));
  await fireEvent.click(view.getByRole("menuitem", { name: "New address" }));
  const address = await view.findByRole("dialog", {
    name: "New address for “School”",
  });
  expect(address.scrollWidth).toBeLessThanOrEqual(address.clientWidth);
  document.documentElement.style.removeProperty("--text-scale");
});

