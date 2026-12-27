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

  it("disconnects_one_phone", async () => {
    const user = userEvent.setup();
    connect("calendar", {
      "DELETE /api/v1/me/app-passwords/ap-1": json(undefined, 204),
      "DELETE /api/v1/me/app-passwords/ap-2": problem(
        403,
        "urn:stube:problem:forbidden",
        "Forbidden",
      ),
    });
    const rows = await phones();
    await user.click(
      rows.getByRole("button", { name: "Disconnect Spare phone" }),
    );
    expect((await screen.findByRole("alert")).textContent).toContain(
      "Forbidden",
    );
    await user.click(
      rows.getByRole("button", { name: "Disconnect Kitchen phone" }),
    );
    await vi.waitFor(() => {
      expect(rows.queryByText("Kitchen phone")).toBeNull();
    });
    expect(rows.getByText("Spare phone")).toBeTruthy();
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
