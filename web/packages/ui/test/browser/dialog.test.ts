import "@stube/tokens/tokens.css";
import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import DialogHarness from "./DialogHarness.svelte";

describe("Dialog", () => {
  it("traps_focus_and_restores", async () => {
    render(DialogHarness);
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);

    const dialog = screen.getByRole("dialog", { name: "Rename folder" });
    expect(dialog.getAttribute("aria-describedby")).toBeTruthy();
    // Focus moves into the dialog, onto its first control.
    expect(document.activeElement).toBe(screen.getByLabelText("Name"));

    const inside = (): boolean => dialog.contains(document.activeElement);
    for (let i = 0; i < 5; i++) {
      await userEvent.keyboard("{Tab}");
      expect(inside()).toBe(true);
    }
    for (let i = 0; i < 5; i++) {
      await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
      expect(inside()).toBe(true);
    }

    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("action_closes_and_restores_focus", async () => {
    render(DialogHarness);
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("unmounting_open_dialog_restores_focus", async () => {
    render(DialogHarness, { removable: true });
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);
    await userEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("bottom_placement_sits_on_the_bottom_edge", async () => {
    render(DialogHarness, { bottom: true });
    await userEvent.click(screen.getByRole("button", { name: "Rename" }));
    const dialog = screen.getByRole("dialog", { name: "Rename folder" });
    // It slides in; its place is where it comes to rest.
    await Promise.all(dialog.getAnimations().map((a) => a.finished));
    const box = dialog.getBoundingClientRect();
    expect(Math.round(box.bottom)).toBe(window.innerHeight);
    expect(Math.round(box.left + box.width / 2)).toBe(
      Math.round(window.innerWidth / 2),
    );
    expect(getComputedStyle(dialog).borderBottomLeftRadius).toBe("0px");
  });

  it("keeps_to_a_phones_width", async () => {
    await page.viewport(411, 800);
    render(DialogHarness);
    await userEvent.click(screen.getByRole("button", { name: "Rename" }));
    const box = screen
      .getByRole("dialog", { name: "Rename folder" })
      .getBoundingClientRect();
    expect(box.left).toBeGreaterThan(0);
    expect(box.right).toBeLessThan(window.innerWidth);
  });

  it("axe_clean", async () => {
    const { container } = render(DialogHarness);
    await userEvent.click(screen.getByRole("button", { name: "Rename" }));
    expect(await axeViolations(container)).toEqual([]);
  });
});
