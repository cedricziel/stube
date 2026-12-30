import { screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { members, openAdmin } from "./fixtures.ts";

describe("Admin", () => {
  it("an_instance_admin_without_household_management_sees_the_backups", async () => {
    const { ctx } = openAdmin({
      session: { role: "member" },
      api: {
        "GET /api/v1/me": { instance_admin: true },
        "GET /api/v1/system/backup": { backup: null, alert: null },
      },
    });
    expect(await screen.findByText("No backup recorded yet")).toBeTruthy();
    expect(ctx.calls.api).toEqual([
      "GET /api/v1/me",
      "GET /api/v1/me",
      "GET /api/v1/system/backup",
    ]);
  });

  it("member_sees_forbidden_and_no_member_data", async () => {
    const { ctx } = openAdmin({
      route: "/members",
      session: { role: "member" },
      api: { "GET /api/v1/household/members": members },
    });
    expect((await screen.findByRole("heading", { level: 2 })).textContent).toBe(
      "Only household owners and admins can use Admin",
    );
    // Only their own account is read, to see whether they run the server.
    expect(ctx.calls.api).toEqual(["GET /api/v1/me"]);
    expect(screen.queryByRole("navigation")).toBeNull();
  });

  it("root_opens_the_backups_for_who_runs_the_server", async () => {
    openAdmin({
      api: {
        "GET /api/v1/me": { instance_admin: true },
        "GET /api/v1/system/backup": { backup: null, alert: null },
      },
    });
    expect(
      await screen.findByRole("heading", { level: 2, name: "Backups" }),
    ).toBeTruthy();
    expect(
      screen
        .getByRole("link", { name: "Backups" })
        .getAttribute("aria-current"),
    ).toBe("page");
    // Said once, not as the page's title and again above the text.
    expect(screen.getAllByRole("heading", { name: "Backups" })).toHaveLength(1);
  });

  it("root_opens_members_for_an_owner_who_does_not_run_the_server", async () => {
    openAdmin({
      api: {
        "GET /api/v1/me": { instance_admin: false },
        "GET /api/v1/household": { id: "h", name: "Home" },
        "GET /api/v1/household/members": members,
      },
    });
    expect(
      await screen.findByRole("heading", { level: 2, name: "Members" }),
    ).toBeTruthy();
    expect(screen.queryByRole("link", { name: "Backups" })).toBeNull();
  });
});
