import { screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Appearance, AppearanceAccess } from "../../src/settings/index.ts";
import { axeViolations } from "../axe.ts";
import { openSettings } from "./fixtures.ts";

/** Stands in for the shell, which applies and saves every change. */
function shellAppearance(saved = true) {
  let current: Appearance = {
    theme: "system",
    contrast: "system",
    motion: "system",
    dock: "bottom",
  };
  const changes: Partial<Appearance>[] = [];
  const access: AppearanceAccess = {
    current: () => current,
    set(change) {
      changes.push(change);
      current = { ...current, ...change };
    },
    saved,
  };
  return { access, changes, current: () => current };
}

describe("Settings appearance", () => {
  it("dark_theme_applies_and_persists", async () => {
    const user = userEvent.setup();
    const shell = shellAppearance();
    openSettings({ route: "/appearance", appearance: shell.access });
    const dark = await screen.findByRole("radio", { name: "Dark" });
    await user.click(dark);
    expect(shell.changes).toEqual([{ theme: "dark" }]);
    expect(shell.current().theme).toBe("dark");
    expect((dark as HTMLInputElement).checked).toBe(true);
    expect(screen.queryByText(/until you reload/)).toBeNull();
  });

  it("shows_the_current_choices", () => {
    const shell = shellAppearance();
    shell.access.set({ contrast: "more", motion: "reduced", dock: "left" });
    openSettings({ route: "/appearance", appearance: shell.access });
    for (const name of ["More contrast", "Reduce motion", "Left", "System"])
      expect(
        (screen.getAllByRole("radio", { name })[0] as HTMLInputElement).checked,
      ).toBe(true);
  });

  it("dock_position_is_sent_to_the_shell", async () => {
    const user = userEvent.setup();
    const shell = shellAppearance();
    openSettings({ route: "/appearance", appearance: shell.access });
    await user.click(screen.getByRole("radio", { name: "Right" }));
    expect(shell.changes).toEqual([{ dock: "right" }]);
  });

  it("unsaved_desktop_says_changes_last_until_reload", () => {
    openSettings({
      route: "/appearance",
      appearance: shellAppearance(false).access,
    });
    expect(screen.getByText(/until you reload/)).toBeTruthy();
  });

  it("axe_clean", async () => {
    const { el } = openSettings({
      route: "/appearance",
      appearance: shellAppearance().access,
    });
    await screen.findByRole("heading", { name: "Appearance" });
    expect(await axeViolations(el)).toEqual([]);
  });
});
