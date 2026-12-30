import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Button } from "../src/index.ts";
import { axeViolations } from "./axe.ts";
import { text } from "./snippet.ts";

describe("Button", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onclick = vi.fn();
    render(Button, { children: text("Save"), onclick });
    const button = screen.getByRole("button", { name: "Save" });
    expect(button).toHaveProperty("type", "button");

    await user.tab();
    expect(document.activeElement).toBe(button);
    await user.keyboard("{Enter}");
    await user.keyboard(" ");
    expect(onclick).toHaveBeenCalledTimes(2);
  });

  it("disabled_is_skipped_and_loading_is_busy", async () => {
    const user = userEvent.setup();
    const onclick = vi.fn();
    const { rerender } = render(Button, {
      children: text("Save"),
      onclick,
      disabled: true,
    });
    await user.tab();
    expect(document.activeElement).toBe(document.body);

    await rerender({ disabled: false, loading: true });
    const button = screen.getByRole("button", { name: "Save" });
    expect(button.getAttribute("aria-busy")).toBe("true");
    expect(button.getAttribute("aria-disabled")).toBe("true");
    await user.click(button);
    expect(onclick).not.toHaveBeenCalled();
  });

  it("keeps_caller_class", () => {
    render(Button, { children: text("Save"), class: "wide" });
    expect(screen.getByRole("button").classList).toContain("wide");
  });

  it("danger_outline_is_its_own_variant", () => {
    render(Button, { children: text("Delete"), variant: "danger-outline" });
    expect(screen.getByRole("button").classList).toContain("danger-outline");
  });

  it("axe_clean", async () => {
    const { container } = render(Button, {
      children: text("Delete"),
      variant: "danger",
    });
    expect(await axeViolations(container)).toEqual([]);
  });
});
