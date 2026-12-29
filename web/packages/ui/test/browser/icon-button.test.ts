import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { IconButton, MenuButton } from "../../src/index.ts";
import { axeViolations } from "../axe.ts";

/** The words of the tooltip in view, if any. */
const tip = (): string | undefined =>
  document.querySelector(".tooltip:popover-open")?.textContent.trim();
const shown = (): Element => {
  const found = document.querySelector(".tooltip:popover-open");
  if (!found) throw new Error("no tooltip");
  return found;
};
const button = () => screen.getByRole("button", { name: "Close preview" });
const show = (more = {}) =>
  render(IconButton, { label: "Close preview", icon: "close", ...more });

describe("The tooltip of an icon-only button", () => {
  it("the_pointer_shows_the_name_until_it_leaves", async () => {
    const { container } = show();
    await userEvent.hover(button());
    await expect.poll(tip).toBe("Close preview");
    const box = document.querySelector(".tooltip")?.getBoundingClientRect();
    expect(box?.top).toBeGreaterThanOrEqual(
      button().getBoundingClientRect().bottom,
    );
    expect(await axeViolations(container)).toEqual([]);
    await userEvent.unhover(button());
    await expect.poll(tip).toBeUndefined();
  });

  it.each(["inset: 0 auto auto 0", "inset: auto 0 0 auto"])(
    "it_stays_in_the_window_at %s",
    async (place) => {
      show();
      button().style.cssText = `position: fixed; width: 36px; height: 36px; ${place}`;
      await userEvent.hover(button());
      await expect.poll(tip).toBe("Close preview");
      const box = shown().getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(window.innerWidth);
      expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
      // Beside the button, not over it.
      const at = button().getBoundingClientRect();
      expect(box.top >= at.bottom || box.bottom <= at.top).toBe(true);
    },
  );

  it("the_keyboard_shows_it_and_escape_hides_it", async () => {
    show();
    await userEvent.tab();
    expect(document.activeElement).toBe(button());
    await expect.poll(tip).toBe("Close preview");
    // The name is not read a second time as a description.
    expect(button().getAttribute("aria-describedby")).toBeNull();
    expect(
      document.querySelector(".tooltip")?.getAttribute("aria-hidden"),
    ).toBe("true");
    await userEvent.keyboard("{Escape}");
    await expect.poll(tip).toBeUndefined();
  });

  it("a_finger_and_a_click_show_none", async () => {
    show();
    await fireEvent.pointerEnter(button(), { pointerType: "touch" });
    await userEvent.click(button());
    await new Promise((resolve) => setTimeout(resolve, 700));
    expect(tip()).toBeUndefined();
  });

  it("a_tip_of_its_own_replaces_the_name", async () => {
    show({ tip: "Close (Esc)" });
    await userEvent.hover(button());
    await expect.poll(tip).toBe("Close (Esc)");
    // It says more than the name, so it is read too.
    const described = button().getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent.trim()).toBe(
      "Close (Esc)",
    );
  });

  it("a_menu_button_keeps_its_menu_in_place", async () => {
    render(MenuButton, {
      label: "More",
      icon: "more",
      items: [{ id: "a", label: "Rename", onselect: () => undefined }],
    });
    const more = screen.getByRole("button", { name: "More" });
    await userEvent.hover(more);
    await expect.poll(tip).toBe("More");
    await userEvent.click(more);
    await expect.poll(tip).toBeUndefined();
    const menu = screen.getByRole("menu").getBoundingClientRect();
    const at = more.getBoundingClientRect();
    expect(Math.abs(menu.top - at.bottom)).toBeLessThan(12);
  });
});
