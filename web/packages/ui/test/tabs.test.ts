import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { axeViolations } from "./axe.ts";
import TabsHarness from "./TabsHarness.svelte";

describe("Tabs", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onchange = vi.fn();
    render(TabsHarness, { onchange });
    expect(screen.getByRole("tablist", { name: "Settings" })).toBeTruthy();
    const general = screen.getByRole("tab", { name: "General" });
    expect(general.getAttribute("aria-selected")).toBe("true");
    const panel = screen.getByRole("tabpanel", { name: "General" });
    expect(panel.textContent).toContain("Panel general");

    await user.tab();
    expect(document.activeElement).toBe(general);
    // Arrows select (automatic activation) and wrap.
    await user.keyboard("{ArrowLeft}");
    const apps = screen.getByRole("tab", { name: "Apps" });
    expect(document.activeElement).toBe(apps);
    expect(apps.getAttribute("aria-selected")).toBe("true");
    expect(onchange).toHaveBeenLastCalledWith("apps");
    expect(
      screen.getByRole("tabpanel", { name: "Apps" }).textContent,
    ).toContain("Panel apps");
    await user.keyboard("{Home}");
    expect(document.activeElement).toBe(general);

    // Only the selected tab is a tab stop; Tab moves into the panel.
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("tabpanel"));
  });

  it("click_selects", async () => {
    const user = userEvent.setup();
    render(TabsHarness);
    await user.click(screen.getByRole("tab", { name: "Storage" }));
    expect(screen.getByRole("tabpanel", { name: "Storage" })).toBeTruthy();
  });

  it("ids_with_spaces_keep_the_panel_named", () => {
    render(TabsHarness, { spaced: true });
    expect(screen.getByRole("tabpanel", { name: "File sharing" })).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { container } = render(TabsHarness);
    expect(await axeViolations(container)).toEqual([]);
  });
});
