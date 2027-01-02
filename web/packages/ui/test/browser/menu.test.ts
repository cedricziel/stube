import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../tokens/dist/tokens.css";
import { axeViolations } from "../axe.ts";
import MenuHarness from "./MenuHarness.svelte";
import MenuRadioHarness from "./MenuRadioHarness.svelte";

const focused = (): string | null | undefined =>
  document.activeElement?.textContent.trim();

describe("MenuButton", () => {
  it("enter_opens_arrow_moves_escape_returns_focus", async () => {
    const onselect = vi.fn();
    render(MenuHarness, { onselect });
    const button = screen.getByRole("button", { name: "Actions" });
    expect(button.getAttribute("aria-haspopup")).toBe("menu");
    button.focus();

    await userEvent.keyboard("{Enter}");
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("menu", { name: "Actions" })).toBeTruthy();
    expect(focused()).toBe("Rename");

    // Disabled items are skipped; the ends wrap.
    await userEvent.keyboard("{ArrowDown}");
    expect(focused()).toBe("Share");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}");
    expect(focused()).toBe("Rename");
    await userEvent.keyboard("{End}");
    expect(focused()).toBe("Delete");
    await userEvent.keyboard("s");
    expect(focused()).toBe("Share");

    await userEvent.keyboard("{Escape}");
    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(button);
    expect(onselect).not.toHaveBeenCalled();

    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe("Delete");
    await userEvent.keyboard("{Enter}");
    expect(onselect).toHaveBeenCalledWith("delete");
    expect(document.activeElement).toBe(button);
  });

  it("keeps_the_keyboard_inside_an_app", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const root = host.attachShadow({ mode: "open" });
    const onselect = vi.fn();
    const target = root.appendChild(document.createElement("div"));
    render(MenuHarness, { target, props: { onselect } });
    const button = root.querySelector("button");
    const inside = () => root.activeElement?.textContent.trim();
    button?.focus();

    await userEvent.keyboard("{ArrowDown}");
    await vi.waitFor(() => {
      expect(inside()).toBe("Rename");
    });
    await userEvent.keyboard("{Escape}");
    await vi.waitFor(() => {
      expect(button?.getAttribute("aria-expanded")).toBe("false");
    });
    expect(root.activeElement).toBe(button);
    await userEvent.keyboard("{ArrowUp}");
    await vi.waitFor(() => {
      expect(inside()).toBe("Delete");
    });
    // Where a dialog that the choice opens goes back to.
    let back: Element | null = null;
    onselect.mockImplementation(() => (back = root.activeElement));
    await userEvent.keyboard("{Enter}");
    expect(onselect).toHaveBeenCalledWith("delete");
    expect(back).toBe(button);
    expect(root.activeElement).toBe(button);
    host.remove();
  });

  it("click_selects_and_outside_click_closes", async () => {
    const onselect = vi.fn();
    render(MenuHarness, { onselect });
    const button = screen.getByRole("button", { name: "Actions" });
    await userEvent.click(button);
    await userEvent.click(screen.getByRole("menuitem", { name: "Share" }));
    expect(onselect).toHaveBeenCalledWith("share");
    expect(button.getAttribute("aria-expanded")).toBe("false");

    await userEvent.click(button);
    await userEvent.click(document.body, { position: { x: 400, y: 400 } });
    expect(button.getAttribute("aria-expanded")).toBe("false");
  });

  it("space_activates_and_repeated_letters_cycle", async () => {
    const onselect = vi.fn();
    render(MenuHarness, { onselect });
    const button = screen.getByRole("button", { name: "Actions" });
    button.focus();
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard("ss");
    expect(focused()).toBe("Save");
    await userEvent.keyboard("{Home}");
    // Outside a type-ahead run, Space activates.
    await new Promise((resolve) => setTimeout(resolve, 600));
    await userEvent.keyboard(" ");
    expect(onselect).toHaveBeenCalledWith("rename");
  });

  it("opens_away_from_a_corner_without_covering_its_button", async () => {
    render(MenuHarness, { onselect: vi.fn(), icon: "menu" });
    const button = screen.getByRole("button", { name: "Actions" });
    button.style.cssText += "; position: fixed; inset: auto 0 0 auto";
    await userEvent.click(button);

    const box = screen
      .getByRole("menu", { name: "Actions" })
      .getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(0);
    expect(box.top).toBeGreaterThanOrEqual(0);
    expect(box.right).toBeLessThanOrEqual(window.innerWidth);
    expect(box.bottom).toBeLessThanOrEqual(button.getBoundingClientRect().top);
  });

  it("fits_a_phone_with_text_twice_as_large", async () => {
    const [width, height] = [window.innerWidth, window.innerHeight];
    document.documentElement.style.fontSize = "32px";
    try {
      await page.viewport(320, 640);
      render(MenuHarness, { onselect: vi.fn(), icon: "menu" });
      const button = screen.getByRole("button", { name: "Actions" });
      button.style.cssText += "; position: fixed; inset: auto auto 0 50%";
      await userEvent.click(button);

      const box = screen
        .getByRole("menu", { name: "Actions" })
        .getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(8);
      expect(box.right).toBeLessThanOrEqual(312);
      expect(box.top).toBeGreaterThanOrEqual(0);
      expect(box.bottom).toBeLessThanOrEqual(
        button.getBoundingClientRect().top,
      );
    } finally {
      document.documentElement.style.fontSize = "";
      await page.viewport(width, height);
    }
  });

  it("keeps_focus_that_an_item_moved", async () => {
    render(MenuHarness, { onselect: () => undefined });
    await userEvent.click(screen.getByRole("button", { name: "Actions" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Share" }));
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(document.activeElement).toBe(screen.getByLabelText("Share with"));
  });

  it("icon_trigger_is_named_by_label_and_opens_on_arrow", async () => {
    render(MenuHarness, { onselect: vi.fn(), icon: "menu" });
    const button = screen.getByRole("button", { name: "Actions" });
    expect(button.textContent.trim()).toBe("");
    button.focus();
    await userEvent.keyboard("{ArrowUp}");
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(focused()).toBe("Delete");
  });

  it("axe_clean", async () => {
    const { container } = render(MenuHarness, { onselect: () => undefined });
    await userEvent.click(screen.getByRole("button", { name: "Actions" }));
    // A command is no choice, and says nothing about being checked.
    expect(screen.queryAllByRole("menuitemradio")).toEqual([]);
    for (const item of screen.getAllByRole("menuitem"))
      expect(item.hasAttribute("aria-checked")).toBe(false);
    expect(await axeViolations(container)).toEqual([]);
  });
});

describe("A menu of one choice", () => {
  const button = () => screen.getByRole("button", { name: "Show" });
  const radios = () => screen.getAllByRole("menuitemradio");
  const checked = () =>
    radios().map((item) => [
      item.textContent.trim(),
      item.getAttribute("aria-checked"),
    ]);

  it("says_which_one_is_chosen", async () => {
    render(MenuRadioHarness);

    await userEvent.click(button());

    expect(checked()).toEqual([
      ["All", "false"],
      ["Photos", "true"],
      ["Videos", "false"],
    ]);
    // The named menu is what groups them.
    const menu = screen.getByRole("menu", { name: "Show" });
    expect(radios().every((item) => item.parentElement === menu)).toBe(true);
    // The tick is the sign for the eye, and only the chosen one has it.
    expect(radios().map((item) => item.querySelector("svg") !== null)).toEqual([
      false,
      true,
      false,
    ]);
    expect(await axeViolations(document.body)).toEqual([]);
  });

  it("is_walked_and_chosen_by_keyboard", async () => {
    const onselect = vi.fn();
    render(MenuRadioHarness, { onselect });
    button().focus();

    await userEvent.keyboard("{Enter}");
    expect(focused()).toBe("All");
    await userEvent.keyboard("{ArrowUp}");
    expect(focused()).toBe("Videos");
    await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}");
    expect(focused()).toBe("Videos");
    await userEvent.keyboard(" ");

    expect(onselect).toHaveBeenCalledWith("videos");
    expect(document.activeElement).toBe(button());
    await userEvent.keyboard("{Enter}");
    // The menu takes the focus a moment after it opens: a letter before that is lost.
    await expect.poll(focused).toBe("All");
    await userEvent.keyboard("v");
    expect(focused()).toBe("Videos");
    expect(document.activeElement?.getAttribute("aria-checked")).toBe("true");
  });
});
