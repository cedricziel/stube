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

const folder = (more: object = {}) => ({
  id: "media",
  path: PATH,
  read_only: true,
  configured_households: [],
  admin_households: [],
  effective_households: [],
  state_at_startup: "present",
  overlaps_server_folders: false,
  ...more,
});

const api = (mounts: object[] = [folder()]) => ({
  ...storage,
  "GET /api/v1/me": { instance_admin: true },
  "GET /api/v1/system/backup": { backup: null, alert: null },
  [LIST]: { items: mounts },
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
    openAdmin({ route: "/storage", api: api([]) });
    await user.click(
      await screen.findByRole("button", { name: "Show folders" }),
    );
    expect(await screen.findByText(/names no folders yet/)).toBeTruthy();
  });
});
