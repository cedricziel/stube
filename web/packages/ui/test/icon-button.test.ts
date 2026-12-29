import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { IconButton } from "../src/index.ts";
import { axeViolations } from "./axe.ts";

describe("IconButton", () => {
  it("keyboard_and_roles", async () => {
    const user = userEvent.setup();
    const onclick = vi.fn();
    render(IconButton, { label: "Close window", icon: "close", onclick });
    const button = screen.getByRole("button", { name: "Close window" });
    const svg = button.querySelector("svg");
    expect(svg?.getAttribute("aria-hidden")).toBe("true");
    expect(svg?.querySelector("use")?.getAttribute("href")).toMatch(
      /#icon-close$/,
    );

    await user.tab();
    await user.keyboard("{Enter}");
    expect(onclick).toHaveBeenCalledOnce();
  });

  it("shows_a_caption_under_the_icon_and_keeps_its_name", () => {
    render(IconButton, {
      label: "Open apps",
      icon: "menu",
      caption: "Apps",
    });
    const button = screen.getByRole("button", { name: "Open apps" });

    expect(button.querySelector(".caption")?.textContent).toBe("Apps");
  });

  it("axe_clean", async () => {
    const { container } = render(IconButton, { label: "Menu", icon: "menu" });
    expect(await axeViolations(container)).toEqual([]);
  });
});
