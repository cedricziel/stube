import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { axeViolations } from "../axe.ts";
import { json, openAdmin, problem, storage } from "./fixtures.ts";

const HOME = "0190aa00-0000-7000-8000-000000000001";
const LAKE = "0190aa00-0000-7000-8000-000000000002";
const PATH = "/srv/example/media";
const PUT = "PUT /api/v1/admin/files/mounts/media/households";
const LIST = "GET /api/v1/admin/files/mounts";
const ROOTS = "GET /api/v1/admin/files/mount-roots";
const DISK = "GET /api/v1/admin/files/mount-roots/disk/folders";
const STALE = "urn:stube:problem:precondition-failed";
const ADDED = "added-0123456789abcdef";

const folder = (more: object = {}) => ({
  id: "media",
  path: PATH,
  read_only: true,
  configured_households: [],
  admin_households: [],
  effective_households: [],
  state_at_startup: "present",
  overlaps_server_folders: false,
  label: "media",
  added: null,
  ...more,
});

const films = (more: object = {}, withheld: string | null = null) =>
  folder({
    id: ADDED,
    path: "/srv/example/disk/films",
    label: "Films",
    added: { root: "disk", path: "films", withheld },
    ...more,
  });

const api = (
  mounts: object[] = [folder()],
  roots: object[] = [{ id: "disk", path: "/srv/example/disk" }],
) => ({
  ...storage,
  "GET /api/v1/me": { instance_admin: true },
  "GET /api/v1/system/backup": { backup: null, alert: null },
  [LIST]: { items: mounts },
  [ROOTS]: { items: roots },
  [`${DISK}?path=`]: {
    items: ["films", "series"].map((name) => ({ name, path: name })),
    more: false,
  },
  [`${DISK}?path=films`]: { items: [], more: false },
  "GET /api/v1/admin/households": {
    items: [
      { id: `stube:core:household:${HOME}`, name: "Example family" },
      { id: `stube:core:household:${LAKE}`, name: "Lake house" },
    ],
    next_cursor: null,
  },
});

type User = ReturnType<typeof userEvent.setup>;

const show = async (user: User) => {
  await user.click(await screen.findByRole("button", { name: "Show folders" }));
  return within(await screen.findByRole("list", { name: "Folders" }));
};
const choose = async (user: User) => {
  const list = await show(user);
  await user.click(
    list.getByRole("button", { name: "Choose households for media" }),
  );
  return within(screen.getByRole("dialog", { name: "Who may use media?" }));
};

describe("Admin: folders on the server's disks", () => {
  it("offers_a_folder_to_a_household", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    const { ctx, el } = openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [PUT]: async (request: Request) => {
          sent.push(await request.json());
          return json(folder({ admin_households: [LAKE] }));
        },
      },
    });
    const dialog = await choose(user);
    expect(await axeViolations(el)).toEqual([]);
    await user.click(dialog.getByRole("checkbox", { name: "Lake house" }));
    await user.click(dialog.getByRole("button", { name: "Save" }));

    const list = within(await screen.findByRole("list", { name: "Folders" }));
    expect(await list.findByText("Lake house")).toBeTruthy();
    expect(list.getByText(PATH)).toBeTruthy();
    expect(sent).toEqual([{ households: [LAKE] }]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ctx.calls.api).toContain(PUT);
  });

  it("says_what_to_change_when_a_folder_overlaps_stubes_own", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: api([folder({ overlaps_server_folders: true })]),
    });
    const list = await show(user);
    expect(
      list.getByText(/Name another folder in the settings file/),
    ).toBeTruthy();
  });

  it("two_admins_do_not_undo_each_other", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    let reads = 0;
    openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [LIST]: () =>
          ++reads === 1
            ? json({ items: [folder()] }, 200, { etag: '"v1"' })
            : json({ items: [folder({ admin_households: [HOME] })] }, 200, {
                etag: '"v2"',
              }),
        [PUT]: async (request: Request) => {
          const { households } = (await request.json()) as {
            households: string[];
          };
          sent.push([request.headers.get("If-Match"), households]);
          return sent.length === 1
            ? problem(412, STALE, "The settings changed meanwhile")
            : json(folder({ admin_households: households }), 200, {
                etag: '"v3"',
              });
        },
      },
    });
    const dialog = await choose(user);
    await user.click(dialog.getByRole("checkbox", { name: "Lake house" }));
    await user.click(dialog.getByRole("button", { name: "Save" }));

    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Someone else made a change",
    );
    const box = (name: string) =>
      dialog.getByRole<HTMLInputElement>("checkbox", { name });
    expect(box("Example family").checked).toBe(true);
    expect(box("Lake house").checked).toBe(false);

    await user.click(box("Lake house"));
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect(
      await screen.findByText("Example family and Lake house"),
    ).toBeTruthy();
    expect(sent).toEqual([
      ['"v1"', [LAKE]],
      ['"v2"', [HOME, LAKE]],
    ]);
  });

  it("a_folder_someone_else_removed_leaves_the_list", async () => {
    const user = userEvent.setup();
    let reads = 0;
    const { ctx } = openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [LIST]: () => json({ items: ++reads === 1 ? [films()] : [] }),
        [`DELETE /api/v1/admin/files/mounts/${ADDED}`]: () =>
          problem(412, STALE, "The settings changed meanwhile"),
      },
    });
    const list = await show(user);
    await user.click(list.getByRole("button", { name: "More for Films" }));
    await user.click(
      screen.getByRole("menuitem", { name: "Remove…", hidden: true }),
    );
    await user.click(screen.getByRole("button", { name: "Remove" }));

    expect(await screen.findByText(/No folder is offered yet/)).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ctx.calls.toast.at(-1)).toMatchObject({
      message: "Someone else has removed Films.",
    });
  });

  it("every_household_replaces_the_single_ones", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    openAdmin({
      route: "/storage",
      api: {
        ...api([folder({ admin_households: [HOME] })]),
        [PUT]: async (request: Request) => {
          sent.push(await request.json());
          return json(folder({ admin_households: ["*"] }));
        },
      },
    });
    const dialog = await choose(user);
    await user.click(dialog.getByRole("checkbox", { name: "Every household" }));
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Every household")).toBeTruthy();
    expect(sent).toEqual([{ households: ["*"] }]);
  });

  it("what_the_settings_file_says_cannot_be_changed_here", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: api([
        folder({ configured_households: [HOME] }),
        folder({
          id: "archive",
          label: "archive",
          configured_households: ["*"],
          state_at_startup: "missing",
        }),
      ]),
    });
    const list = await show(user);
    expect(list.getByText("Set in the settings file")).toBeTruthy();
    expect(list.getByText(/was not there when Stube started/)).toBeTruthy();
    expect(
      list.queryByRole("button", { name: "Choose households for archive" }),
    ).toBeNull();
    await user.click(
      list.getByRole("button", { name: "Choose households for media" }),
    );
    const box = screen.getByRole<HTMLInputElement>("checkbox", {
      name: "Example family",
    });
    expect([box.checked, box.disabled]).toEqual([true, true]);
  });

  it("a_refused_step_up_changes_nothing_and_says_so", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [PUT]: () =>
          problem(
            401,
            "urn:stube:problem:step-up-required",
            "Confirm it's you to continue",
          ),
      },
    });
    const dialog = await choose(user);
    await user.click(dialog.getByRole("checkbox", { name: "Lake house" }));
    await user.click(dialog.getByRole("button", { name: "Save" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "Confirm it's you",
    );
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("No household yet")).toBeTruthy();
  });

  it("asks_for_no_admin_sign_in_before_it_is_opened", async () => {
    const { ctx } = openAdmin({ route: "/storage", api: api() });
    await screen.findByRole("button", { name: "Show folders" });
    expect(ctx.calls.api).not.toContain(LIST);
  });

  it("a_household_admin_sees_neither_the_section_nor_a_path", async () => {
    const { ctx, el } = openAdmin({
      route: "/storage",
      api: { ...api(), "GET /api/v1/me": { instance_admin: false } },
    });
    await screen.findByRole("table", { name: "Storage quotas" });
    expect(screen.queryByText("Folders on the server's disks")).toBeNull();
    expect(el.textContent).not.toContain(PATH);
    expect(ctx.calls.api).not.toContain(LIST);
  });

  it("who_runs_the_server_without_managing_the_household_sees_it", async () => {
    openAdmin({ route: "/", session: { role: "member" }, api: api() });
    expect(
      await screen.findByRole("button", { name: "Show folders" }),
    ).toBeTruthy();
  });

  it("no_folder_in_the_settings_file_says_so", async () => {
    const user = userEvent.setup();
    openAdmin({ route: "/storage", api: api([], []) });
    await user.click(
      await screen.findByRole("button", { name: "Show folders" }),
    );
    expect(await screen.findByText(/names no folders yet/)).toBeTruthy();
  });

  it("adds_a_folder_and_then_asks_who_may_use_it", async () => {
    const user = userEvent.setup();
    const sent: unknown[] = [];
    const { el } = openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [LIST]: () => json({ items: sent.length === 0 ? [] : [films()] }),
        "POST /api/v1/admin/files/mounts": async (request: Request) => {
          sent.push(await request.json());
          expect(request.headers.get("Idempotency-Key")).toBeTruthy();
          return json(films(), 201);
        },
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Show folders" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Add a folder…" }),
    );
    const dialog = within(screen.getByRole("dialog", { name: "Add a folder" }));
    // The top folder itself is not one to add.
    const add = await dialog.findByRole<HTMLButtonElement>("button", {
      name: "Add folder",
    });
    expect(add.disabled).toBe(true);
    await user.click(await dialog.findByRole("button", { name: "films" }));
    expect(await dialog.findByText("No folders inside.")).toBeTruthy();
    expect(dialog.getByText("/srv/example/disk/films")).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
    const name = dialog.getByRole("textbox", { name: "Name" });
    await user.clear(name);
    await user.type(name, "Films");
    await user.click(dialog.getByRole("button", { name: "Add films" }));

    expect(
      await screen.findByRole("dialog", { name: "Who may use Films?" }),
    ).toBeTruthy();
    expect(sent).toEqual([{ root: "disk", path: "films", label: "Films" }]);
  });

  it("says_why_a_folder_was_not_added", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: {
        ...api([]),
        "POST /api/v1/admin/files/mounts": () =>
          problem(
            409,
            "urn:stube:problem:files:folder-added",
            "This folder was added already",
          ),
      },
    });
    await user.click(
      await screen.findByRole("button", { name: "Show folders" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "Add a folder…" }),
    );
    const dialog = within(screen.getByRole("dialog", { name: "Add a folder" }));
    await user.click(await dialog.findByRole("button", { name: "films" }));
    await user.click(await dialog.findByRole("button", { name: "Add films" }));
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "added already",
    );
    await user.click(dialog.getByRole("button", { name: "Up" }));
    expect(await dialog.findByRole("button", { name: "series" })).toBeTruthy();
  });

  it("without_a_top_folder_nothing_can_be_added", async () => {
    const user = userEvent.setup();
    openAdmin({ route: "/storage", api: api([folder()], []) });
    const list = await show(user);
    expect(screen.queryByRole("button", { name: "Add a folder…" })).toBeNull();
    expect(list.queryByRole("button", { name: "More for media" })).toBeNull();
  });

  it("removing_names_who_loses_the_folder", async () => {
    const user = userEvent.setup();
    let items = [films({ admin_households: [HOME, LAKE] })];
    const { ctx } = openAdmin({
      route: "/storage",
      api: {
        ...api(),
        [LIST]: () => json({ items }),
        [`DELETE /api/v1/admin/files/mounts/${ADDED}`]: () => {
          items = [];
          return new Response(null, { status: 204 });
        },
      },
    });
    const list = await show(user);
    await user.click(list.getByRole("button", { name: "More for Films" }));
    await user.click(
      screen.getByRole("menuitem", { name: "Remove…", hidden: true }),
    );
    const dialog = within(
      screen.getByRole("dialog", { name: "Remove Films?" }),
    );
    expect(
      dialog.getByText(/May use it now: Example family and Lake house\./),
    ).toBeTruthy();
    expect(dialog.getByText(/shares and links do not come back/)).toBeTruthy();
    await user.click(dialog.getByRole("button", { name: "Remove" }));
    expect(await screen.findByText(/No folder is offered yet/)).toBeTruthy();
    expect(ctx.calls.api).toContain(
      `DELETE /api/v1/admin/files/mounts/${ADDED}`,
    );
  });

  it("removing_says_when_every_household_may_use_the_folder", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: api([films({ admin_households: ["*"] })]),
    });
    const list = await show(user);
    await user.click(list.getByRole("button", { name: "More for Films" }));
    await user.click(
      screen.getByRole("menuitem", { name: "Remove…", hidden: true }),
    );

    const dialog = screen.getByRole("dialog", { name: "Remove Films?" });
    expect(dialog.textContent).toContain("Every household may use it now.");
  });

  it("says_when_a_disk_gives_no_answer", async () => {
    const state_at_startup = "unreadable";
    openAdmin({
      route: "/storage",
      api: api([folder({ state_at_startup }), films({ state_at_startup })]),
    });

    const list = await show(userEvent.setup());

    expect(list.getByText(/could not read this folder when it/)).toBeTruthy();
    expect(list.getByText(/cannot read this folder now/)).toBeTruthy();
  });

  it("renames_an_added_folder", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: {
        ...api([films()]),
        [`PUT /api/v1/admin/files/mounts/${ADDED}`]: async (request: Request) =>
          json(films((await request.json()) as object)),
      },
    });
    const list = await show(user);
    await user.click(list.getByRole("button", { name: "More for Films" }));
    await user.click(
      screen.getByRole("menuitem", { name: "Rename…", hidden: true }),
    );
    const dialog = within(screen.getByRole("dialog", { name: "Rename Films" }));
    const name = dialog.getByRole("textbox", { name: "Name" });
    await user.clear(name);
    await user.type(name, "Old films");
    await user.click(dialog.getByRole("button", { name: "Rename" }));
    expect(await screen.findByText("Old films")).toBeTruthy();
  });

  it("after_a_restore_the_folder_is_used_once_it_is_confirmed", async () => {
    const user = userEvent.setup();
    openAdmin({
      route: "/storage",
      api: {
        ...api([films({}, "restored")]),
        [`POST /api/v1/admin/files/mounts/${ADDED}/confirm`]: films(),
      },
    });
    const list = await show(user);
    expect(list.getByText(/restored from a backup/)).toBeTruthy();
    await user.click(
      list.getByRole("button", { name: "Use this folder: Films" }),
    );
    await expect
      .poll(() => screen.queryByText(/restored from a backup/))
      .toBeNull();
  });
});
