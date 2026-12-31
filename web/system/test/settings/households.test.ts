import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { members } from "../admin/fixtures.ts";
import { axeViolations } from "../axe.ts";
import { ACCOUNT, json, me, openSettings, problem } from "./fixtures.ts";

const home = {
  id: "stube:core:household:00000000-0000-7000-8000-000000000002",
  name: "Lovelace",
  role: "member",
  current: true,
};
const club = {
  id: "stube:core:household:00000000-0000-7000-8000-000000000003",
  name: "Chess club",
  role: "owner",
  current: false,
};
/** The caller's own membership, as it appears in the path. */
const api = {
  "GET /api/v1/me/households": { items: [home, club], next_cursor: null },
};

function fakeAccount() {
  return {
    switchTo: vi.fn<(id: string) => Promise<void>>(() => Promise.resolve()),
    signOut: vi.fn(() => Promise.resolve()),
    unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
    restart: () => Promise.resolve(true),
  };
}

const list = async () =>
  within(await screen.findByRole("list", { name: "Your households" }));

async function leave(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    await screen.findByRole("button", { name: "Leave Lovelace" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  expect(
    dialog.getByText(
      /Unless you join again, your private calendar, calendars that only you can see, your private contacts and your private task list are deleted after 30 days\..*Calendars that you share stay for the people who can see them\./s,
    ),
  ).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Leave household" }));
  return dialog;
}

describe("Settings: households", () => {
  it.each(["member", "owner"] as const)(
    "current_roster_rechecks_access as %s",
    async (role) => {
      const user = userEvent.setup();
      let allowed = true;
      const { el } = openSettings({
        route: "/households",
        session: { role },
        api: {
          ...api,
          "GET /api/v1/household/members": () =>
            allowed
              ? json(members)
              : problem(403, "urn:stube:problem:forbidden", "Access denied"),
        },
      });
      const open = await screen.findByRole("button", {
        name: "Members of Lovelace",
      });
      expect(
        screen.queryByRole("button", { name: "Members of Chess club" }),
      ).toBeNull();
      await user.click(open);
      const dialog = within(
        screen.getByRole("dialog", { name: "Members of Lovelace" }),
      );
      expect(await dialog.findByText("Grace Hopper")).toBeTruthy();
      expect(dialog.getByText("Owner")).toBeTruthy();
      expect(dialog.queryByText(/grace@example/)).toBeNull();
      expect(dialog.queryByRole("combobox")).toBeNull();
      expect(dialog.queryByRole("textbox")).toBeNull();
      expect(dialog.getAllByRole("button")).toHaveLength(1);
      expect(await axeViolations(el)).toEqual([]);
      await user.click(dialog.getByRole("button", { name: "Close" }));
      allowed = false;
      await user.click(open);
      expect(await screen.findByText("Access denied")).toBeTruthy();
      expect(screen.queryByText("Grace Hopper")).toBeNull();
    },
  );

  it("lists_households_with_role_and_current", async () => {
    openSettings({ route: "/households", api, account: fakeAccount() });
    const [first, second] = (await list()).getAllByRole("listitem");
    expect(first?.textContent).toContain("Lovelace");
    expect(first?.textContent).toContain("Member");
    expect(first?.textContent).toContain("Current");
    expect(second?.textContent).toContain("Chess club");
    expect(second?.textContent).toContain("Owner");
    expect(second?.textContent).not.toContain("Current");
  });

  it("switch_goes_through_the_shell", async () => {
    const user = userEvent.setup();
    const account = fakeAccount();
    openSettings({ route: "/households", api, account });
    await user.click(
      (await list()).getByRole("button", { name: "Switch to Chess club" }),
    );
    expect(account.switchTo).toHaveBeenCalledWith(club.id);
  });

  it("leave_calls_delete_own_membership", async () => {
    const user = userEvent.setup();
    const account = fakeAccount();
    const { ctx } = openSettings({
      route: "/households",
      api: {
        ...api,
        [`DELETE /api/v1/household/members/${ACCOUNT}`]: json(undefined, 204),
      },
      account,
    });
    await leave(user);
    await vi.waitFor(() => {
      expect(account.switchTo).toHaveBeenCalledWith(club.id);
    });
    expect(ctx.calls.api).toContain(
      `DELETE /api/v1/household/members/${ACCOUNT}`,
    );
  });

  it("leave_kept_by_an_open_window_says_what_to_do", async () => {
    const user = userEvent.setup();
    openSettings({
      route: "/households",
      api: {
        ...api,
        [`DELETE /api/v1/household/members/${ACCOUNT}`]: json(undefined, 204),
      },
      // A window's close guard declined, so the page stays.
      account: fakeAccount(),
    });
    await leave(user);
    expect((await screen.findByRole("alert")).textContent).toContain(
      "You left Lovelace. Switch to another household to keep using Stube.",
    );
    expect((await list()).queryByText("Lovelace")).toBeNull();
  });

  it("leaving_the_only_household_signs_out", async () => {
    const user = userEvent.setup();
    const account = fakeAccount();
    openSettings({
      route: "/households",
      api: {
        "GET /api/v1/me/households": { items: [home] },
        [`DELETE /api/v1/household/members/${ACCOUNT}`]: json(undefined, 204),
      },
      account,
    });
    await leave(user);
    await vi.waitFor(() => {
      expect(account.signOut).toHaveBeenCalled();
    });
    expect(account.switchTo).not.toHaveBeenCalled();
  });

  it("refused_leave_keeps_dialog_with_problem", async () => {
    const user = userEvent.setup();
    const account = fakeAccount();
    openSettings({
      route: "/households",
      api: {
        ...api,
        [`DELETE /api/v1/household/members/${ACCOUNT}`]: problem(
          409,
          "urn:stube:problem:conflict",
          "Conflict",
          { detail: "The last owner cannot leave" },
        ),
      },
      account,
    });
    const dialog = await leave(user);
    expect((await dialog.findByRole("alert")).textContent).toContain(
      "The last owner cannot leave",
    );
    expect(account.switchTo).not.toHaveBeenCalled();
  });

  it("instance_admin_creates_household", async () => {
    const user = userEvent.setup();
    const bodies: unknown[] = [];
    const { ctx } = openSettings({
      route: "/households",
      api: {
        ...api,
        "GET /api/v1/me": { ...me, instance_admin: true },
        "POST /api/v1/households": async (r: Request) => {
          bodies.push(await r.json());
          return json(
            {
              id: "stube:core:household:00000000-0000-7000-8000-000000000004",
              name: "Garden",
              status: "active",
            },
            201,
          );
        },
      },
      account: fakeAccount(),
    });
    await list();
    await user.type(
      screen.getByRole("textbox", { name: "Household name" }),
      "Garden",
    );
    await user.click(screen.getByRole("button", { name: "Create household" }));
    expect(
      await (await list()).findByRole("button", { name: "Switch to Garden" }),
    ).toBeTruthy();
    expect(bodies).toEqual([{ name: "Garden" }]);
    expect(ctx.calls.toast.map((t) => t.message)).toEqual([
      "Garden was created. You are its owner.",
    ]);
  });

  it("ordinary_account_gets_no_create_form", async () => {
    openSettings({ route: "/households", api, account: fakeAccount() });
    await list();
    expect(
      screen.queryByRole("textbox", { name: "Household name" }),
    ).toBeNull();
  });

  it("axe_clean", async () => {
    const { el } = openSettings({
      route: "/households",
      api: { ...api, "GET /api/v1/me": { ...me, instance_admin: true } },
      account: fakeAccount(),
    });
    await list();
    expect(await axeViolations(el)).toEqual([]);
  });
});
