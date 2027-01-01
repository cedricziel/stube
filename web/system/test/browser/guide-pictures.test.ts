import { screen, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../packages/tokens/dist/fonts.css";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { json, openAdmin, SELF, storage } from "../admin/fixtures.ts";

/**
 * Walks to every screen the server guides show, so a control a guide names cannot go missing
 * unnoticed. A failure names the guide to update. Set to a folder, this saves the pictures too.
 */
const shots = import.meta.env["VITE_GUIDE_SHOTS"] as string | undefined;

const ADA = "stube:core:account:00000000-0000-7000-8000-00000000000b";
const person = (id: string, name: string, instance_admin = false) => ({
  id,
  username: name.toLowerCase(),
  display_name: name,
  status: "active",
  instance_admin,
  recovery_link_expires_at: null,
});
const api = {
  "GET /api/v1/me": { instance_admin: true },
  "GET /api/v1/household": json(
    {
      id: "stube:core:household:1",
      name: "Example family",
      created_at: "2026-01-01T00:00:00Z",
    },
    200,
    { etag: '"3"' },
  ),
  "GET /api/v1/household/join-rules": { items: [], providers: [] },
  "GET /api/v1/household/audit/recoveries": { items: [] },
  "GET /.well-known/stube": { public_url: "https://home.example.org" },
  "GET /api/v1/admin/identity-providers": { items: [] },
  "GET /api/v1/admin/accounts": {
    items: [
      person(SELF, "Sam", true),
      person(ADA, "Ada"),
      person("stube:core:account:x", "Grace"),
    ],
    next_cursor: null,
  },
  [`POST /api/v1/admin/accounts/${ADA}/recovery-link`]: () =>
    json(
      {
        url: "https://home.example.org/recover/example-only",
        expires_at: "2026-12-27T15:00:00Z",
      },
      201,
    ),
};

describe("the screens the server guides show", () => {
  const open = (route: string, more: object = {}): HTMLElement => {
    document.documentElement.dataset["theme"] = "light";
    document.body.style.cssText =
      "margin:0;background:var(--surface);color:var(--ink);font:var(--type-body);font-family:var(--font-sans)";
    const { el } = openAdmin({ route, api: { ...api, ...more } });
    el.style.cssText = "width:1000px;height:640px";
    return el;
  };
  const save = async (name: string): Promise<void> => {
    if (!shots) return;
    await document.fonts.ready;
    await Promise.all(
      document.getAnimations().map((a) => a.finished.catch(() => undefined)),
    );
    await page.screenshot({ path: `${shots}/${name}` });
  };
  const press = async (name: string | RegExp): Promise<void> => {
    await userEvent.click(await screen.findByRole("button", { name }));
  };

  it("operations/backup.md: the last good backup", async () => {
    await page.viewport(1000, 420);
    const el = open("/", {
      "GET /api/v1/system/backup": {
        backup: {
          last_success_at: new Date(Date.now() - 3 * 3_600_000).toISOString(),
          last_outcome: "ok",
        },
        last_update: null,
      },
    });
    el.style.height = "420px";
    await screen.findByText("Last good backup: 3 hours ago");
    await save("backups.png");
  });

  it("operations/account-recovery.md: making a recovery link", async () => {
    await page.viewport(1000, 640);
    open("/sign-in");
    await press("Choose a person");
    await press("Make a recovery link for Ada");
    expect(await screen.findByRole("dialog")).toBeTruthy();
    await save("recovery-link.png");
  });

  it("sign-in-providers.md: adding a provider", async () => {
    await page.viewport(1000, 760);
    open("/sign-in").style.height = "760px";
    await press("Manage sign-in providers");
    await press("Add provider");
    const dialog = within(screen.getByRole("dialog"));
    for (const [field, value] of [
      ["Name", "Kanidm"],
      ["Short name", "kanidm"],
      ["Issuer URL", "https://idm.example.org/oauth2/openid/stube"],
      ["Client ID", "stube"],
      ["Client secret", "example-only"],
    ] as const)
      await userEvent.type(dialog.getByLabelText(field), value);
    await save("sign-in-provider.png");
  });

  it("files-mounts.md: choosing households for a folder", async () => {
    await page.viewport(1000, 640);
    open("/storage", {
      ...storage,
      "GET /api/v1/admin/households": {
        items: [
          { id: "stube:core:household:1", name: "Example family" },
          { id: "stube:core:household:2", name: "Lake house" },
        ],
      },
      "GET /api/v1/admin/files/mounts": {
        items: [
          {
            id: "media",
            path: "/srv/media",
            configured_households: [],
            admin_households: ["1"],
            state_at_startup: "present",
            overlaps_server_folders: false,
            label: "media",
            added: null,
          },
        ],
      },
      "GET /api/v1/admin/files/mount-roots": { items: [] },
    });
    await press("Show folders");
    await press("Choose households for media");
    expect(
      await screen.findByRole("dialog", { name: "Who may use media?" }),
    ).toBeTruthy();
    await save("mount-households.png");
  });

  it("files-mounts.md: adding a folder of a disk", async () => {
    await page.viewport(1000, 720);
    const disk = "GET /api/v1/admin/files/mount-roots/disk/folders?path=";
    const folders = (names: string[], above = "") => ({
      items: names.map((name) => ({ name, path: above + name })),
      more: false,
    });
    open("/storage", {
      ...storage,
      "GET /api/v1/admin/households": { items: [] },
      "GET /api/v1/admin/files/mounts": { items: [] },
      "GET /api/v1/admin/files/mount-roots": {
        items: [{ id: "disk", path: "/srv/disk" }],
      },
      [disk]: folders(["Films", "Music archive", "Scans"]),
      [`${disk}Films`]: folders(["2018", "2019", "Family"], "Films/"),
    }).style.height = "720px";
    await press("Show folders");
    await press("Add a folder…");
    await press("Films");
    expect(await screen.findByRole("button", { name: "2019" })).toBeTruthy();
    await save("mount-add.png");
  });

  it("build-a-module.md: reviewing a later version", async () => {
    const action = (
      name: string,
      title: string,
      description: string,
      effect: string,
    ) => ({
      action: name,
      title,
      description,
      effect,
      asks: effect === "delete",
    });
    const before = [
      action(
        "list_items",
        "List items",
        "Lists what an inventory holds.",
        "read",
      ),
      action("add_item", "Add an item", "Adds a thing and its place.", "write"),
    ];
    const version = (number: string, more: object) => ({
      id: number,
      repository: "example/inventory",
      version: number,
      module_id: "inventory",
      module_name: "Inventory",
      sha256:
        "5f0c3d1be0a94c7a8d2f6b1e97c4a3d05b8e2f7196ac4d3b0e5f8a72c1d96b34",
      actions: before,
      failure: null,
      failure_detail: null,
      used_before: false,
      last_approved: false,
      running: false,
      not_running: null,
      requested_at: "2027-01-01T00:00:00Z",
      ...more,
    });
    await page.viewport(1000, 760);
    open("/modules", {
      "GET /api/v1/admin/module-packages": {
        items: [
          version("1.1.0", {
            state: "ready",
            actions: [
              ...before,
              action(
                "remove_item",
                "Remove an item",
                "Deletes a thing from an inventory.",
                "delete",
              ),
            ],
          }),
          version("1.0.0", {
            state: "approved",
            running: true,
            last_approved: true,
          }),
        ],
      },
    }).style.height = "760px";
    await press("Show modules");
    await press("Review Inventory 1.1.0");
    const review = await screen.findByRole("dialog", {
      name: "Let Inventory 1.1.0 run?",
    });
    expect(within(review).getAllByText("New")).toHaveLength(1);
    await save("module-review.png");
  });
});
