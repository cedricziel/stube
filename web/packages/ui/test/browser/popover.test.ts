import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import PopoverHarness from "./PopoverHarness.svelte";

/** The popover a trigger toggles. */
const openPopover = (trigger: HTMLElement): HTMLElement => {
  const el = document.getElementById(
    trigger.getAttribute("aria-controls") ?? "",
  );
  if (!el) throw new Error("the trigger controls no popover");
  return el;
};

describe("Popover", () => {
  it("keyboard_and_roles", async () => {
    render(PopoverHarness);
    const trigger = screen.getByRole("button", { name: "Details" });
    trigger.focus();
    await userEvent.keyboard("{Enter}");
    const dialog = screen.getByRole("dialog", { name: "Storage" });
    expect(dialog.matches(":popover-open")).toBe(true);
    expect(trigger.getAttribute("aria-expanded")).toBe("true");

    await userEvent.keyboard("{Escape}");
    expect(dialog.matches(":popover-open")).toBe(false);
    expect(trigger.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(trigger);
  });

  it("stays_inside_the_viewport_when_its_trigger_is_in_a_corner", async () => {
    render(PopoverHarness);
    const trigger = screen.getByRole("button", { name: "Details" });
    trigger.style.cssText += "; position: fixed; inset: auto 0 0 auto";
    await userEvent.click(trigger);

    const box = openPopover(trigger).getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.top).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
    expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
  });

  it("spans_a_phone_viewport_when_neither_side_of_its_trigger_has_room", async () => {
    await page.viewport(360, 640);
    try {
      render(PopoverHarness);
      const trigger = screen.getByRole("button", { name: "Details" });
      trigger.style.cssText += "; position: fixed; inset: auto auto 0 55%";
      const dialog = openPopover(trigger);
      // Content that cannot shrink, like a list with a minimum width.
      const wide = document.createElement("div");
      wide.style.minInlineSize = "16rem";
      dialog.append(wide);
      await userEvent.click(trigger);

      const box = dialog.getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(window.innerWidth);
      expect(box.bottom).toBeLessThanOrEqual(window.innerHeight);
    } finally {
      await page.viewport(414, 896);
    }
  });

  it("axe_clean", async () => {
    const { container } = render(PopoverHarness);
    await userEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("Tooltip", () => {
  it("keyboard_and_roles", async () => {
    render(PopoverHarness);
    const trigger = screen.getByRole("button", { name: "Sort" });
    const described = trigger.getAttribute("aria-describedby") ?? "";
    expect(document.getElementById(described)?.textContent).toBe(
      "Sorts by name",
    );
    const shown = () =>
      document.querySelector(".tooltip:popover-open")?.textContent.trim();
    expect(shown()).toBeUndefined();

    // From "Details" to "Sort", as the keyboard goes.
    await userEvent.tab();
    await userEvent.tab();
    expect(document.activeElement).toBe(trigger);
    await expect.poll(shown).toBe("Sorts by name");
    await userEvent.keyboard("{Escape}");
    await expect.poll(shown).toBeUndefined();
    expect(document.activeElement).toBe(trigger);
  });

  it("axe_clean", async () => {
    const { container } = render(PopoverHarness);
    screen.getByRole("button", { name: "Sort" }).focus();
    expect(await axeViolations(container)).toEqual([]);
  });
});
