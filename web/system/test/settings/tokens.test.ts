import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openSettings, problem } from "./fixtures.ts";

const discovery = {
  public_url: "https://home.example",
  modules: [
    { id: "files", version: "0.1.0", api: "/api/files/v1", protocols: [] },
    {
      id: "photos",
      version: "0.1.0",
      api: "/api/photos/v1",
      protocols: [],
    },
  ],
};
const backup = {
  id: "pat-1",
  name: "Backup script",
  prefix: "stube_pat_Ab",
  scopes: ["files:read"],
  expires_at: "2027-02-01T08:00:00Z",
  created_at: "2026-11-03T08:00:00Z",
  last_used_at: "2026-12-05T03:00:00Z",
};
const api = {
  "GET /.well-known/stube": discovery,
  "GET /api/v1/me/app-passwords": { items: [] },
  "GET /api/v1/me/tokens": { items: [backup], next_cursor: null },
};
const SECRET = "stube_pat_0123456789abcdefghijklmnopqrstuvwxyzABCDEFG";

/** Answers a creation as the server would, keeping each body sent. */
const create = (bodies: unknown[]) => async (r: Request) => {
  const body = (await r.json()) as { name: string; scopes: string[] };
  bodies.push(body);
  return json(
    {
      ...body,
      id: "pat-2",
      prefix: "stube_pat_01",
      expires_at: "2027-03-06T10:00:00Z",
      created_at: "2026-12-06T10:00:00Z",
      last_used_at: null,
      token: SECRET,
    },
    201,
  );
};

const list = async () =>
  within(await screen.findByRole("list", { name: "Access tokens" }));

async function fillCreate(user: ReturnType<typeof userEvent.setup>) {
  await list();
  await user.click(screen.getByRole("button", { name: "Create token" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.type(dialog.getByRole("textbox", { name: "Name" }), "Sync job");
  await user.click(dialog.getByRole("checkbox", { name: "Files" }));
  return dialog;
}

describe("Settings: access tokens", () => {
  it("token_shown_once_read_only_by_default", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openSettings({
      route: "/app-passwords",
      api: { ...api, "POST /api/v1/me/tokens": create(bodies) },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect(await dialog.findByText(SECRET)).toBeTruthy();
    expect(bodies).toEqual([
      { name: "Sync job", scopes: ["files:read"], expires_in_days: 90 },
    ]);

    await user.click(dialog.getByRole("button", { name: "Done" }));
    expect(screen.queryByText(SECRET)).toBeNull();
    expect((await list()).getByText("Sync job")).toBeTruthy();
  });

  it("changes_and_expiry_are_sent", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    openSettings({
      route: "/app-passwords",
      api: { ...api, "POST /api/v1/me/tokens": create(bodies) },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("switch", { name: "Allow changes" }));
    await user.click(dialog.getByRole("combobox", { name: "Expires after" }));
    await user.click(screen.getByRole("option", { name: "1 year" }));
    await user.click(dialog.getByRole("button", { name: "Create" }));
    await dialog.findByText(SECRET);
    expect(bodies).toEqual([
      {
        name: "Sync job",
        scopes: ["files:read", "files:write"],
        expires_in_days: 365,
      },
    ]);
  });

  it("lists_tokens_with_access_and_expiry", async () => {
    openSettings({ route: "/app-passwords", api });
    const [row] = (await list()).getAllByRole("listitem");
    expect(row?.textContent).toContain("Backup script");
    expect(row?.textContent).toContain("Files (read only)");
    expect(row?.textContent).toContain("expires Feb 1, 2027");
  });

  it("revoke_deletes_token", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      route: "/app-passwords",
      api: { ...api, "DELETE /api/v1/me/tokens/pat-1": json(undefined, 204) },
    });
    const rows = await list();
    await user.click(
      rows.getByRole("button", { name: "Revoke Backup script" }),
    );
    await vi.waitFor(() => {
      expect(rows.queryByText("Backup script")).toBeNull();
    });
    expect(ctx.calls.api).toContain("DELETE /api/v1/me/tokens/pat-1");
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Backup script no longer works.",
    ]);
  });

  it("retried_creation_reuses_idempotency_key", async () => {
    const user = userEvent.setup();
    const keys: (string | null)[] = [];
    openSettings({
      route: "/app-passwords",
      api: {
        ...api,
        "POST /api/v1/me/tokens": (r: Request) => {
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

  it("refused_scope_shows_problem", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/app-passwords",
      api: {
        ...api,
        "POST /api/v1/me/tokens": problem(
          403,
          "urn:stube:problem:forbidden",
          "Forbidden",
          { detail: "You cannot grant files:read here" },
        ),
      },
    });
    const dialog = await fillCreate(user);
    await user.click(dialog.getByRole("button", { name: "Create" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "You cannot grant files:read here",
    );
  });

  it("axe_clean", async () => {
    const { el } = openSettings({ route: "/app-passwords", api });
    await list();
    expect(await axeViolations(el)).toEqual([]);
  });
});
