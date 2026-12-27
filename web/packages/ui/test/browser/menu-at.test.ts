import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { cdp, userEvent } from "vitest/browser";
import MenuAtHarness from "./MenuAtHarness.svelte";

const photo = () => screen.getByRole("button", { name: "Photo" });
const item = (name: string) => screen.getByRole("menuitem", { name });
const open = () => document.querySelector("#at-menu:popover-open") !== null;
const ask = () => userEvent.click(photo(), { button: "right" });

describe("Menu at a point", () => {
  it("opens_by_a_right_click_stays_open_and_returns_focus_on_escape", async () => {
    render(MenuAtHarness, { onselect: vi.fn() });

    await ask();

    expect(open()).toBe(true);
    expect(document.activeElement).toBe(item("Open"));
    await userEvent.keyboard("{ArrowDown}");
    expect(document.activeElement).toBe(item("Remove"));
    await userEvent.keyboard("{Escape}");
    expect(document.activeElement).toBe(photo());
    expect(open()).toBe(false);
  });

  it("closes_on_a_press_outside_and_opens_again", async () => {
    render(MenuAtHarness, { onselect: vi.fn() });
    await ask();

    await userEvent.click(screen.getByText("Elsewhere"));
    await expect.poll(open).toBe(false);
    await ask();

    expect(open()).toBe(true);
  });

  it("gives_focus_back_before_the_chosen_item_runs", async () => {
    let focused: Element | null = null;
    render(MenuAtHarness, {
      onselect: () => {
        focused = document.activeElement;
      },
    });
    await ask();

    await userEvent.click(item("Open"));

    expect(focused).toBe(photo());
    expect(open()).toBe(false);
  });

  it("hides_the_key_hints_where_nothing_can_hover", async () => {
    render(MenuAtHarness, { onselect: vi.fn() });
    await ask();
    const hint = () => item("Open").querySelector(".hint");
    expect(hint()?.checkVisibility()).toBe(true);
    // Touch emulation is what makes `(hover: none)` match in Chromium.
    const session = cdp() as unknown as {
      send: (method: string, params: object) => Promise<unknown>;
    };
    await session.send("Emulation.setTouchEmulationEnabled", {
      enabled: true,
      maxTouchPoints: 1,
    });
    try {
      expect(matchMedia("(hover: none)").matches).toBe(true);
      expect(hint()?.checkVisibility()).toBe(false);
    } finally {
      await session.send("Emulation.setTouchEmulationEnabled", {
        enabled: false,
      });
    }
  });
});
