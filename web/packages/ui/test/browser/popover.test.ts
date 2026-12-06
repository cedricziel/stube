import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import PopoverHarness from "./PopoverHarness.svelte";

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
    const tip = document.getElementById(
      trigger.getAttribute("aria-describedby") ?? "",
    );
    expect(tip?.getAttribute("role")).toBe("tooltip");
    expect(tip?.textContent).toBe("Sorts by name");
    expect(tip?.matches(":popover-open")).toBe(false);

    trigger.focus();
    await expect.poll(() => tip?.matches(":popover-open")).toBe(true);
    await userEvent.keyboard("{Escape}");
    expect(tip?.matches(":popover-open")).toBe(false);
    expect(document.activeElement).toBe(trigger);
  });

  it("axe_clean", async () => {
    const { container } = render(PopoverHarness);
    screen.getByRole("button", { name: "Sort" }).focus();
    expect(await axeViolations(container)).toEqual([]);
  });
});
