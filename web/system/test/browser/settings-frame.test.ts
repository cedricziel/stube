import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { axeViolations } from "../axe.ts";
import { openAdmin } from "../admin/fixtures.ts";
import { json, openSettings } from "../settings/fixtures.ts";

const api = {
  "GET /api/v1/storage/usage": json({
    account: { used_bytes: 12e9, reserved_bytes: 0, limit_bytes: 50e9 },
    household: null,
  }),
};

function onPhone(route: string) {
  const opened = openSettings({ route, api });
  opened.el.style.cssText = "width: 390px; height: 720px";
  return opened;
}

const listShown = () =>
  screen.queryByRole("navigation", { name: "Settings" }) !== null;

describe("Settings on a desktop", () => {
  it("household_storage_tiles_line_up", async () => {
    const level = { used_bytes: 60e9, reserved_bytes: 1e9, limit_bytes: null };
    const { el } = openSettings({
      route: "/storage",
      api: {
        "GET /api/v1/storage/usage": json({ account: level, household: level }),
      },
    });
    el.style.cssText = "width: 1100px; height: 720px";
    const tops = (
      await screen.findAllByText(
        /^(Household used|Reserved for uploads|Household quota)$/,
      )
    ).map((label) => label.getBoundingClientRect().top);
    expect(tops).toHaveLength(3);
    expect(new Set(tops).size).toBe(1);
  });
});

describe("Settings on a phone", () => {
  it("phone_shows_the_list_then_one_section", async () => {
    const { el, ctx } = onPhone("/");
    await waitFor(() => {
      expect(screen.queryByRole("heading", { name: "Profile" })).toBeNull();
    });
    expect(await axeViolations(el)).toEqual([]);

    const storage = screen.getByRole("link", { name: "Storage" });
    storage.focus();
    await userEvent.keyboard("{Enter}");

    expect(
      await screen.findByRole("heading", { name: "Storage", level: 2 }),
    ).toBeTruthy();
    expect(listShown()).toBe(false);
    const back = screen.getByRole("link", { name: "Settings" });
    await waitFor(() => {
      expect(document.activeElement).toBe(back);
    });
    expect(await axeViolations(el)).toEqual([]);

    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("link", { name: "Storage" }),
      );
    });
    expect(ctx.calls.navigate.map((n) => n.path)).toEqual(["/storage", "/"]);
  });

  it("the_arrow_sits_in_the_middle_of_its_row", async () => {
    onPhone("/");
    const row = await screen.findByRole("link", { name: "Storage" });
    const middle = (e: Element) => {
      const box = e.getBoundingClientRect();
      return box.top + box.height / 2;
    };
    await waitFor(() => {
      const arrow = row.querySelector(".onward svg");
      if (!arrow) throw new Error("no arrow");
      expect(Math.abs(middle(arrow) - middle(row))).toBeLessThanOrEqual(1);
    });
  });

  it("deep_link_on_a_phone_has_a_way_back", async () => {
    onPhone("/storage");
    expect(await screen.findByRole("link", { name: "Settings" })).toBeTruthy();
    expect(listShown()).toBe(false);
  });

  it("wide_window_shows_list_and_profile", async () => {
    const { el } = openSettings();
    el.style.cssText = "width: 1000px; height: 720px";
    expect(
      await screen.findByRole("heading", { name: "Profile" }),
    ).toBeTruthy();
    expect(listShown()).toBe(true);
    expect(screen.queryByRole("link", { name: "Settings" })).toBeNull();
  });

  it("admin_keeps_its_links_above_the_section", async () => {
    const { el } = openAdmin({
      route: "/overview",
      api: { "GET /api/v1/household": { id: "h", name: "Home" } },
    });
    el.style.cssText = "width: 390px; height: 720px";
    expect(
      await screen.findByRole("navigation", { name: "Admin" }),
    ).toBeTruthy();
    expect(
      el.querySelector(".content")?.getBoundingClientRect().height,
    ).toBeGreaterThan(0);
    expect(screen.queryByRole("link", { name: "Admin" })).toBeNull();
  });
});
