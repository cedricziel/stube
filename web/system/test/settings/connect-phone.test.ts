import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

const HOME = "stube:core:household:00000000-0000-7000-8000-000000000002";
const SECRET = "stube_app_0123456789abcdefghijklmnopqrstuvwxyzABCDEFG";

const password = (id: string, name: string, app: string, more = {}) => ({
  id,
  name,
  prefix: "stube_app_Xy",
  household_id: HOME,
  scopes: [`${app}:read`, `${app}:write`],
  created_at: "2026-11-02T08:00:00Z",
  last_used_at: null,
  ...more,
});

const passwords = [
  password("ap-1", "Kitchen phone", "calendar", {
    last_used_at: "2026-12-20T09:30:00Z",
  }),
  password("ap-2", "Spare phone", "calendar"),
  password("ap-3", "Car", "music"),
  password("ap-4", "Cabin phone", "calendar", {
    household_id: "stube:core:household:00000000-0000-7000-8000-000000000009",
  }),
  password("ap-5", "Address phone", "contacts"),
];

const api = {
  "GET /.well-known/stube": {
    public_url: "https://home.example",
    modules: [
      { id: "calendar", protocols: ["caldav"] },
      { id: "contacts", protocols: ["carddav"] },
      { id: "tasks", protocols: ["caldav"] },
      { id: "music", protocols: ["subsonic"] },
    ],
  },
  "GET /api/v1/me/app-passwords": { items: passwords, next_cursor: null },
  "GET /api/v1/me/tokens": { items: [] },
};

const connect = (app: string, more: Record<string, unknown> = {}) =>
  openSettings({
    route: `/app-passwords?connect=${app}`,
    api: { ...api, ...more },
  });

const phones = async () =>
  within(await screen.findByRole("list", { name: "Connected phones" }));

/** Names a phone and asks for its password. */
async function create(user: ReturnType<typeof userEvent.setup>) {
  await phones();
  await user.click(screen.getByRole("button", { name: "Create app password" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.type(
    dialog.getByRole("textbox", { name: "Device name" }),
    "New phone",
  );
  await user.click(dialog.getByRole("button", { name: "Create" }));
  return dialog;
}

const answer = async (request: Request) =>
  json(
    {
      ...password("ap-9", "New phone", "calendar"),
      ...((await request.json()) as object),
      password: SECRET,
    },
    201,
  );

describe("Settings: connect a phone", () => {
  it("shows_address_username_and_steps", async () => {
    const user = userEvent.setup();
    const { el, ctx } = connect("contacts");
    await phones();
    expect(
      screen.getByRole("heading", { name: "Connect a phone to Contacts" }),
    ).toBeTruthy();
    expect(screen.queryByText("Access tokens")).toBeNull();

    await user.click(
      screen.getByRole("button", { name: "Copy server address" }),
    );
    expect(await navigator.clipboard.readText()).toBe(
      "https://home.example/dav/contacts/",
    );
    await user.click(screen.getByRole("button", { name: "Copy username" }));
    expect(await navigator.clipboard.readText()).toBe("ada");
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Server address copied.",
      "Username copied.",
    ]);

    expect(screen.getByText(/Add CardDAV Account/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Android" }));
    expect(screen.getByText(/needs an extra app/)).toBeTruthy();
    expect(screen.getByText(/Select Private and Household/)).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("names_both_calendars", async () => {
    const user = userEvent.setup();
    connect("calendar");
    await phones();
    await user.click(screen.getByRole("tab", { name: "iPhone" }));
    expect(screen.getByText(/Private for your own events/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Mac" }));
    expect(screen.getByText(/Private for your own events/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Android" }));
    expect(screen.getByText(/Select Private and Household/)).toBeTruthy();
  });

  it("connects_tasks_to_the_reminders", async () => {
    const user = userEvent.setup();
    const { el } = connect("tasks");
    await phones();
    expect(
      screen.getByRole("heading", { name: "Connect a phone to Tasks" }),
    ).toBeTruthy();
    expect(screen.getByText("https://home.example/dav/tasks/")).toBeTruthy();
    expect(
      screen.getByText(/Apps, Reminders and Reminders Accounts/),
    ).toBeTruthy();
    expect(screen.getByText(/names they have in Stube/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Mac" }));
    expect(screen.getByText(/Turn on Reminders/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Android" }));
    expect(
      screen.getByText(/an app for tasks that works with it/),
    ).toBeTruthy();
    // Its lists have names of their own.
    expect(screen.queryByText(/Household|Calendar|events/)).toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("lists_only_this_app_and_household", async () => {
    connect("calendar");
    const rows = (await phones()).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(rows[0]?.textContent).toContain("Kitchen phone");
    expect(rows[0]?.textContent).toMatch(/Last used Dec 20, 2026/);
    expect(rows[1]?.textContent).toContain("Never used");
  });

  it("creates_for_one_app_and_shows_it_once", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    connect("calendar", {
      "POST /api/v1/me/app-passwords": async (r: Request) => {
        bodies.push(await r.clone().json());
        return answer(r);
      },
    });
    const dialog = await create(user);
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(dialog.queryByRole("checkbox")).toBeNull();
    expect(dialog.getByText("https://home.example/dav/calendar/")).toBeTruthy();
    expect(dialog.getByText("ada")).toBeTruthy();
    expect(dialog.getByText(/Add CalDAV Account/)).toBeTruthy();
    expect(bodies).toEqual([
      { name: "New phone", scopes: ["calendar:read", "calendar:write"] },
    ]);
    await user.click(dialog.getByRole("button", { name: "Copy password" }));
    expect(await navigator.clipboard.readText()).toBe(SECRET);

    await user.click(dialog.getByRole("button", { name: "Done" }));
    expect(screen.queryByText(SECRET)).toBeNull();
    expect((await phones()).getByText("New phone")).toBeTruthy();
  });

  it("denied_creation_shows_no_password", async () => {
    const user = userEvent.setup();
    connect("calendar", {
      "POST /api/v1/me/app-passwords": problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
        { detail: "You cannot create app passwords here" },
      ),
    });
    const dialog = await create(user);
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "You cannot create app passwords here",
    );
    expect(dialog.queryByRole("button", { name: "Copy password" })).toBeNull();
  });

  it("retry_reuses_the_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    connect("calendar", {
      "POST /api/v1/me/app-passwords": (r: Request) => {
        keys.push(r.headers.get("Idempotency-Key"));
        if (keys.length === 1) throw new TypeError("Failed to fetch");
        return answer(r);
      },
    });
    const dialog = await create(user);
    await dialog.findByRole("alert");
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(keys[0]).toBeTruthy();
    expect(keys).toEqual([keys[0], keys[0]]);
  });

  it("disconnects_one_phone_after_a_confirmation", async () => {
    const user = userEvent.setup();
    const deleted: string[] = [];
    connect("calendar", {
      "DELETE /api/v1/me/app-passwords/ap-1": () => {
        deleted.push("ap-1");
        return json(undefined, 204);
      },
      "DELETE /api/v1/me/app-passwords/ap-2": problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
      ),
    });
    const rows = await phones();
    const ask = async (name: string) => {
      await user.click(
        rows.getByRole("button", { name: `Disconnect ${name}` }),
      );
      return within(screen.getByRole("dialog"));
    };
    let dialog = await ask("Kitchen phone");
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(deleted).toEqual([]);

    dialog = await ask("Spare phone");
    await user.click(dialog.getByRole("button", { name: "Disconnect" }));
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Forbidden",
    );
    dialog = await ask("Kitchen phone");
    await user.click(dialog.getByRole("button", { name: "Disconnect" }));
    await vi.waitFor(() => {
      expect(rows.queryByText("Kitchen phone")).toBeNull();
    });
    expect(rows.getByText("Spare phone")).toBeTruthy();
  });

  it("names_the_other_apps_a_disconnect_cuts_off", async () => {
    const user = userEvent.setup();
    connect("calendar", {
      "GET /api/v1/me/app-passwords": {
        items: [
          password("ap-1", "Old phone", "calendar", {
            scopes: ["calendar:read", "music:read", "music:write"],
          }),
        ],
        next_cursor: null,
      },
    });
    const rows = await phones();
    expect(rows.getByText(/Also opens Music/)).toBeTruthy();
    await user.click(
      rows.getByRole("button", { name: "Disconnect Old phone" }),
    );
    expect(screen.getByRole("dialog").textContent).toContain(
      "It also stops opening Music.",
    );
  });

  it("closing_waits_for_the_answer_but_not_forever", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const user = userEvent.setup({
        advanceTimers: (ms) => vi.advanceTimersByTime(ms),
      });
      let lists = 0;
      let aborted = false;
      connect("calendar", {
        "GET /api/v1/me/app-passwords": () => {
          lists++;
          return json({ items: passwords, next_cursor: null });
        },
        "POST /api/v1/me/app-passwords": (r: Request) =>
          new Promise<Response>((_, reject) => {
            r.signal.addEventListener("abort", () => {
              aborted = true;
              reject(new DOMException("aborted", "AbortError"));
            });
          }),
      });
      const dialog = await create(user);
      const cancel = dialog.getByRole<HTMLButtonElement>("button", {
        name: "Cancel",
      });
      expect(cancel.disabled).toBe(true);
      await user.keyboard("{Escape}");
      expect(screen.queryByRole("dialog")).toBeTruthy();

      await vi.advanceTimersByTimeAsync(30_000);
      expect(dialog.getByRole("status").textContent).toContain("no answer");
      expect(cancel.disabled).toBe(false);
      expect(lists).toBe(1);
      await user.click(cancel);
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(aborted).toBe(true);
      expect((await screen.findByRole("alert")).textContent).toMatch(
        /New phone.*unused.*Disconnect/s,
      );
      await vi.waitFor(() => {
        expect(lists).toBe(2);
      });
    } finally {
      vi.useRealTimers();
    }
  });

  it("an_unconfirmed_creation_reloads_the_list", async () => {
    const user = userEvent.setup();
    const made = password("ap-9", "New phone", "calendar");
    let asked = 0;
    connect("calendar", {
      "GET /api/v1/me/app-passwords": () =>
        json({
          items: asked ? [...passwords, made] : passwords,
          next_cursor: null,
        }),
      "POST /api/v1/me/app-passwords": () => {
        if (++asked === 1) throw new TypeError("Failed to fetch");
        return json({ ...made, password: SECRET }, 201);
      },
    });
    const dialog = await create(user);
    await dialog.findByRole("alert");
    const listed = () =>
      within(
        screen.getByRole("list", { name: "Connected phones", hidden: true }),
      ).queryAllByText("New phone");
    await vi.waitFor(() => {
      expect(listed()).toHaveLength(1);
    });
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(listed()).toHaveLength(1);
    await user.click(dialog.getByRole("button", { name: "Done" }));
    expect(screen.queryByText(/unused/)).toBeNull();
  });

  it("names_the_steps_as_apple_does", async () => {
    const user = userEvent.setup();
    connect("contacts");
    await phones();
    expect(screen.getByText(/Contact Accounts/)).toBeTruthy();
    expect(
      screen.getByText(/Add Account, then Other, then Add CardDAV Account/),
    ).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Mac" }));
    expect(screen.getByText(/Internet Accounts/)).toBeTruthy();
    expect(screen.getByText(/then CardDAV account/)).toBeTruthy();
    expect(screen.getByText(/Private for your own contacts/)).toBeTruthy();
    expect(screen.getByText(/look in Stube whether/)).toBeTruthy();
  });

  it.each([
    ["iPhone", "iPhone", 5],
    ["MacIntel", "Mac", 0],
    ["MacIntel", "iPhone", 5],
    ["Linux armv81", "Android", 5],
    ["Win32", "iPhone", 0],
  ])("shows_this_device_first %s %s", async (platform, first, touch) => {
    vi.stubGlobal("navigator", {
      platform,
      maxTouchPoints: touch,
      userAgent: first === "Android" ? "Mozilla/5.0 (Linux; Android 16)" : "",
      clipboard: navigator.clipboard,
    });
    try {
      connect("calendar");
      await phones();
      const tabs = screen.getAllByRole("tab");
      expect(tabs).toHaveLength(3);
      expect(tabs[0]?.textContent.trim()).toBe(first);
      expect(tabs[0]?.getAttribute("aria-selected")).toBe("true");
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it.each([
    ["https://home.example", /also away from home/],
    ["http://home.example", /cannot use this address.*runs this server/],
    ["https://localhost:8443", /cannot use this address.*runs this server/],
    ["http://127.0.0.1:8080", /cannot use this address.*runs this server/],
    ["https://[::1]", /cannot use this address.*runs this server/],
  ])("says_whether_a_phone_can_reach %s", async (public_url, advice) => {
    connect("calendar", {
      "GET /.well-known/stube": {
        ...api["GET /.well-known/stube"],
        public_url,
      },
    });
    await phones();
    expect(screen.getByText(advice)).toBeTruthy();
  });

  it("a_failed_discovery_offers_a_retry", async () => {
    const user = userEvent.setup();
    let down = true;
    connect("calendar", {
      "GET /.well-known/stube": () =>
        down ? json({}, 503) : json(api["GET /.well-known/stube"]),
    });
    const again = await screen.findByRole("button", { name: "Try again" });
    expect(
      screen.queryByRole("heading", { name: "App passwords and tokens" }),
    ).toBeNull();
    down = false;
    await user.click(again);
    expect((await phones()).getByText("Kitchen phone")).toBeTruthy();
  });

  it("follows_the_link_to_another_app", async () => {
    const { ctx } = connect("calendar");
    expect((await phones()).getByText("Kitchen phone")).toBeTruthy();
    ctx.navigate("/app-passwords?connect=contacts");
    await vi.waitFor(async () => {
      expect((await phones()).getByText("Address phone")).toBeTruthy();
    });
    expect(screen.getByText("https://home.example/dav/contacts/")).toBeTruthy();
    ctx.navigate("/app-passwords");
    expect((await screen.findAllByText("Car")).length).toBe(1);
  });

  it("unknown_app_opens_the_ordinary_section", async () => {
    connect("music");
    expect(
      await screen.findByRole("list", { name: "App passwords" }),
    ).toBeTruthy();
    expect(screen.queryByText(/Connect a phone to/)).toBeNull();
  });
});
