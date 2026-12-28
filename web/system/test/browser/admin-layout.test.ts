import { screen, waitFor, within } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { describe, expect, it } from "vitest";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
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

  /** The Admin navigation of a phone's window, as its owner sees it. */
  async function phoneNavigation(): Promise<HTMLElement> {
    const { el } = openAdmin({
      route: "/overview",
      session: { role: "owner" },
      api: { "GET /api/v1/household": { id: "h", name: "Home" } },
    });
    el.style.cssText = "width: 390px; height: 700px";
    const nav = await screen.findByRole("navigation", { name: "Admin" });
    await waitFor(() => {
      expect(el.querySelector(".frame.compact")).not.toBeNull();
    });
    return nav;
  }

  it("every_tab_is_in_view_on_a_phone", async () => {
    const nav = await phoneNavigation();
    const bottom = nav.getBoundingClientRect().bottom;
    const links = within(nav).getAllByRole("link");
    expect(links.at(-1)?.textContent.trim()).toBe("Household data");
    for (const link of links)
      expect(link.getBoundingClientRect().bottom).toBeLessThanOrEqual(bottom);
  });

  it("tabs_that_do_not_fit_at_large_text_scroll_into_view", async () => {
    document.documentElement.style.fontSize = "300%";
    try {
      const nav = await phoneNavigation();
      expect(nav.getBoundingClientRect().height).toBeLessThanOrEqual(350);
      const last = within(nav).getByRole("link", { name: "Household data" });
      last.focus();
      const box = nav.getBoundingClientRect();
      const link = last.getBoundingClientRect();
      expect(link.top).toBeGreaterThanOrEqual(box.top);
      expect(link.bottom).toBeLessThanOrEqual(box.bottom);
    } finally {
      document.documentElement.style.fontSize = "";
    }
  });
});
