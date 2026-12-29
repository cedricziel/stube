import { screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { openSettings } from "./fixtures.ts";

describe("Settings", () => {
  it("deep_link_opens_sessions", async () => {
    openSettings({
      route: "/sessions",
      api: { "GET /api/v1/me/sessions": { items: [], next_cursor: null } },
    });
    expect(
      await screen.findByRole("heading", { name: "Sessions and devices" }),
    ).toBeTruthy();
    expect(
      screen
        .getByRole("link", { name: "Sessions and devices" })
        .getAttribute("aria-current"),
    ).toBe("page");
  });

  it("root_opens_profile", async () => {
    openSettings();
    expect(
      await screen.findByRole("heading", { name: "Profile" }),
    ).toBeTruthy();
  });

  it("nav_link_navigates_within_the_window", async () => {
    const user = userEvent.setup();
    const { ctx } = openSettings({
      api: { "GET /api/v1/me/sessions": { items: [], next_cursor: null } },
    });
    const link = screen.getByRole("link", { name: "Sessions and devices" });
    expect(link.getAttribute("href")).toBe("/app/system:settings/sessions");
    await user.click(link);
    expect(ctx.calls.navigate).toEqual([{ path: "/sessions", replace: false }]);
    expect(
      await screen.findByRole("heading", { name: "Sessions and devices" }),
    ).toBeTruthy();
  });

  it("nav_is_grouped", () => {
    openSettings();
    const names = (group: string) =>
      within(screen.getByRole("list", { name: group }))
        .getAllByRole("link")
        .map((link) => link.textContent.trim());
    expect(names("You")).toEqual([
      "Profile",
      "Security",
      "Sessions and devices",
      "App passwords and tokens",
    ]);
    expect(names("This home")).toEqual(["Households", "Storage"]);
    expect(names("Stube")).toEqual(["Appearance", "Language", "My data"]);
  });

  it("unmount_removes_the_view", async () => {
    const { el, handle } = openSettings();
    await (await handle).unmount();
    expect(el.childElementCount).toBe(0);
  });
});
