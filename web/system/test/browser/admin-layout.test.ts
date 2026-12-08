import { screen, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import { openAdmin } from "../admin/fixtures.ts";

describe("Admin navigation in a narrow app window", () => {
  it("navigation_uses_full_window_width_when_narrow", async () => {
    const { el } = openAdmin({
      route: "/overview",
      api: { "GET /api/v1/household": { id: "h", name: "Home" } },
    });
    el.style.cssText = "width: 420px; height: 720px";

    const nav = await screen.findByRole("navigation", { name: "Admin" });
    const frame = el.querySelector<HTMLElement>(".frame");
    const content = el.querySelector<HTMLElement>(".content");
    expect(frame).not.toBeNull();
    expect(content).not.toBeNull();
    await waitFor(() => {
      expect(nav.getBoundingClientRect().width).toBeGreaterThan(400);
    });
    expect(nav.getBoundingClientRect().width).toBeGreaterThan(400);
    expect(content?.getBoundingClientRect().top).toBeGreaterThan(
      nav.getBoundingClientRect().top,
    );
  });

  it("navigation_stays_keyboard_accessible_when_narrow", async () => {
    const { el } = openAdmin({
      route: "/overview",
      api: { "GET /api/v1/household": { id: "h", name: "Home" } },
    });
    el.style.cssText = "width: 420px; height: 720px";

    const nav = await screen.findByRole("navigation", { name: "Admin" });
    await waitFor(() => {
      expect(nav.getBoundingClientRect().width).toBeGreaterThan(400);
    });
    const apps = within(nav).getByRole("link", { name: "Apps" });
    apps.focus();
    expect(document.activeElement).toBe(apps);
    await userEvent.keyboard("{Enter}");
    expect(apps.getAttribute("aria-current")).toBe("page");
  });
});
