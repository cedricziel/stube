import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

const discovery = {
  public_url: "https://home.example",
  modules: [
    {
      id: "music",
      version: "0.1.0",
      api: "/api/music/v1",
      protocols: ["subsonic"],
    },
    {
      id: "calendar",
      version: "0.1.0",
      api: "/api/calendar/v1",
      protocols: ["caldav"],
    },
    { id: "files", version: "0.1.0", api: "/api/files/v1", protocols: [] },
  ],
};
const laptop = {
  id: "ap-1",
  name: "Laptop calendar",
  prefix: "stube_app_Xy",
  scopes: ["calendar:read", "calendar:write"],
  created_at: "2026-11-02T08:00:00Z",
  last_used_at: null,
};
const api = {
  "GET /.well-known/stube": discovery,
  "GET /api/v1/me/app-passwords": { items: [laptop], next_cursor: null },
  "GET /api/v1/me/tokens": { items: [] },
};
const SECRET = "stube_app_0123456789abcdefghijklmnopqrstuvwxyzABCDEFG";

/** Answers a creation as the server would, keeping each body sent. */
const create = (bodies: unknown[]) => async (r: Request) => {
  const body = (await r.json()) as { name: string; scopes: string[] };
  bodies.push(body);
  return json(
    {
      ...body,
      id: "ap-2",
      prefix: "stube_app_01",
      created_at: "2026-12-06T10:00:00Z",
      last_used_at: null,
      password: SECRET,
    },
    201,
  );
};

const list = async () =>
  within(await screen.findByRole("list", { name: "App passwords" }));

async function fillCreate(user: ReturnType<typeof userEvent.setup>) {
  await list();
  await user.click(screen.getByRole("button", { name: "Create app password" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.type(
    dialog.getByRole("textbox", { name: "Device name" }),
    "Phone music app",
  );
  await user.click(dialog.getByRole("checkbox", { name: "Music" }));
  return dialog;
}

describe("Settings: app passwords", () => {
  it("secret_shown_once_with_music_url", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openSettings({
      route: "/app-passwords",
      api: { ...api, "POST /api/v1/me/app-passwords": create(bodies) },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(dialog.getByText("https://home.example/dav/music")).toBeTruthy();
    expect(dialog.getByText("ada")).toBeTruthy();
    expect(bodies).toEqual([
      { name: "Phone music app", scopes: ["music:read", "music:write"] },
    ]);

    await user.click(dialog.getByRole("button", { name: "Done" }));
    expect(screen.queryByText(SECRET)).toBeNull();
    expect((await list()).getByText("Phone music app")).toBeTruthy();
  });

  it("shows the mounted CalDAV home including its trailing slash", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/app-passwords",
      api: { ...api, "POST /api/v1/me/app-passwords": create([]) },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("checkbox", { name: "Music" }));
    await user.click(dialog.getByRole("checkbox", { name: "Calendar" }));
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect(
      await dialog.findByText("https://home.example/dav/calendar/"),
    ).toBeTruthy();
  });

  it("offers_only_apps_with_protocols", async () => {
    const user = userEvent.setup();
    openSettings({ route: "/app-passwords", api });
    await list();
    await user.click(
      screen.getByRole("button", { name: "Create app password" }),
    );
    const boxes = within(screen.getByRole("dialog"))
      .getAllByRole("checkbox")
      .map((b) => b.closest("span")?.textContent.trim());
    expect(boxes).toEqual(["Music", "Calendar"]);
  });

  it("create_needs_name_and_app", async () => {
    const user = userEvent.setup();
    openSettings({ route: "/app-passwords", api });
    await list();
    await user.click(
      screen.getByRole("button", { name: "Create app password" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    const createButton = dialog.getByRole("button", { name: "Create" });
    expect(createButton.hasAttribute("disabled")).toBe(true);
    await user.type(
      dialog.getByRole("textbox", { name: "Device name" }),
      "Tablet",
    );
    expect(createButton.hasAttribute("disabled")).toBe(true);
    await user.click(dialog.getByRole("checkbox", { name: "Calendar" }));
    expect(createButton.hasAttribute("disabled")).toBe(false);
  });

  it("lists_app_passwords_with_apps_and_use", async () => {
    openSettings({ route: "/app-passwords", api });
    const [row] = (await list()).getAllByRole("listitem");
    expect(row?.textContent).toContain("Laptop calendar");
    expect(row?.textContent).toContain("Calendar");
    expect(row?.textContent).toContain("Never used");
  });

  it("revoke_deletes_app_password", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      route: "/app-passwords",
      api: {
        ...api,
        "DELETE /api/v1/me/app-passwords/ap-1": json(undefined, 204),
      },
    });
    const rows = await list();
    await user.click(
      rows.getByRole("button", { name: "Revoke Laptop calendar" }),
    );
    await vi.waitFor(() => {
      expect(rows.queryByText("Laptop calendar")).toBeNull();
    });
    expect(ctx.calls.api).toContain("DELETE /api/v1/me/app-passwords/ap-1");
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Laptop calendar can no longer sign in.",
    ]);
  });

  it("retried_creation_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openSettings({
      route: "/app-passwords",
      api: {
        ...api,
        "POST /api/v1/me/app-passwords": (r: Request) => {
          keys.push(r.headers.get("Idempotency-Key"));
          if (keys.length === 1) throw new TypeError("Failed to fetch");
          return create([])(r);
        },
      },
    });
    const dialog = await fillCreate(user);
    const createButton = dialog.getByRole("button", { name: "Create" });
    await user.click(createButton);
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Stube could not be reached",
    );
    await user.click(createButton);
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("refused_creation_shows_problem", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/app-passwords",
      api: {
        ...api,
        "POST /api/v1/me/app-passwords": problem(
          403,
          "urn:stube:problem:forbidden",
          "Forbidden",
          { detail: "You cannot use Music in this household" },
        ),
      },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "You cannot use Music in this household",
    );
  });

  it("axe_clean", async () => {
    const { el } = openSettings({ route: "/app-passwords", api });
    await list();
    expect(await axeViolations(el)).toEqual([]);
  });
});
