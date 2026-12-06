import { screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { members, openAdmin } from "./fixtures.ts";

describe("Admin", () => {
  it("member_sees_forbidden_and_no_member_data", async () => {
    const { ctx } = openAdmin({
      route: "/members",
      session: { role: "member" },
      api: { "GET /api/v1/household/members": members },
    });
    expect((await screen.findByRole("heading", { level: 2 })).textContent).toBe(
      "Only household owners and admins can use Admin",
    );
    expect(ctx.calls.api).toEqual([]);
    expect(screen.queryByRole("navigation")).toBeNull();
  });

  it("root_opens_overview", async () => {
    openAdmin({
      api: { "GET /api/v1/household": { id: "h", name: "Home" } },
    });
    expect(
      await screen.findByRole("heading", { name: "Overview" }),
    ).toBeTruthy();
    expect(
      screen
        .getByRole("link", { name: "Overview" })
        .getAttribute("aria-current"),
    ).toBe("page");
  });
});
