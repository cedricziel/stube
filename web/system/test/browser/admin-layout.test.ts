import { screen, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { openAdmin } from "../admin/fixtures.ts";
import { axeViolations } from "../axe.ts";

describe("Admin navigation in a narrow app window", () => {
  const household = {
    "GET /api/v1/household": { id: "h", name: "Home" },
    "GET /api/v1/me": { instance_admin: true },
  };

  function onPhone(route: string) {
    const opened = openAdmin({
      route,
      session: { role: "owner" },
      api: household,
    });
    opened.el.style.cssText = "width: 390px; height: 700px";
    return opened;
  }

  it("a_phone_lists_the_sections_in_groups", async () => {
    const { el } = onPhone("/");
    const nav = await screen.findByRole("navigation", { name: "Admin" });
    await waitFor(() => {
      expect(el.querySelector(".frame.single")).not.toBeNull();
    });
    const groups = within(nav)
      .getAllByRole("list")
      .map((list) => [
        document
          .getElementById(list.getAttribute("aria-labelledby") ?? "")
          ?.textContent.trim(),
        within(list)
          .getAllByRole("link")
          .map((link) => link.textContent.trim()),
      ]);

    expect(groups).toEqual([
      ["Household", ["Members", "Invitations"]],
      ["Backups and storage", ["Backups", "Storage", "Household data"]],
      ["Setup", ["Apps", "Search", "Sign-in"]],
    ]);
    // Every row has its icon.
    for (const link of within(nav).getAllByRole("link"))
      expect(link.querySelector("svg")).not.toBeNull();
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_phone_opens_one_section_and_returns_to_the_list", async () => {
    const { ctx } = onPhone("/");
    const apps = await screen.findByRole("link", { name: "Apps" });
    apps.focus();
    await userEvent.keyboard("{Enter}");

    expect(
      await screen.findByRole("heading", { name: "Apps", level: 2 }),
    ).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "Admin" })).toBeNull();
    await userEvent.click(screen.getByRole("link", { name: "Admin" }));
    await screen.findByRole("navigation", { name: "Admin" });
    expect(ctx.calls.navigate.map((n) => n.path)).toEqual(["/apps", "/"]);
  });

  it.each([
    ["/overview", "Backups"],
    ["/members", "Members"],
    ["/invitations", "Invitations"],
    ["/apps", "Apps"],
    ["/storage", "Storage"],
    ["/search", "Search"],
    ["/sign-in", "Sign-in"],
    ["/data", "Household data"],
  ])("the_address_%s_still_opens_its_section", async (route, name) => {
    onPhone(route);

    expect(await screen.findByRole("heading", { name, level: 2 })).toBeTruthy();
  });
});
