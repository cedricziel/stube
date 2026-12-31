import "@stube/tokens/tokens.css";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { axeViolations } from "../axe.ts";
import { tabbable } from "../../src/focus.ts";
import DialogHarness from "./DialogHarness.svelte";

describe("Dialog", () => {
  it("one_asked_for_again_right_after_it_closed_stays_open", async () => {
    render(DialogHarness);
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);
    const dialog = screen.getByRole<HTMLDialogElement>("dialog");

    // What Escape does: closed at once, the `close` event a task later. The next click is
    // handled before that task.
    const closed = new Promise((done) => {
      dialog.addEventListener("close", done, { once: true });
    });
    dialog.close();
    await tick();
    await fireEvent.click(opener);
    await closed;
    await tick();

    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(dialog.open).toBe(true);
  });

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

  it("text_that_is_written_in_place_takes_the_focus", () => {
    const root = document.createElement("div");
    root.innerHTML =
      '<p contenteditable="true">Text</p><p contenteditable="true" tabindex="-1">Out</p><button>Save</button>';
    document.body.append(root);
    expect(tabbable(root).map((el) => el.textContent)).toEqual([
      "Text",
      "Save",
    ]);
    root.remove();
  });

  it("action_closes_and_restores_focus", async () => {
    render(DialogHarness);
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("locked_stays_open_on_escape", async () => {
    const { rerender } = render(DialogHarness, { locked: true });
    await userEvent.click(screen.getByRole("button", { name: "Rename" }));
    // Chromium lets a second Escape through a `cancel` handler alone.
    await userEvent.keyboard("{Escape}{Escape}{Escape}");
    expect(screen.getByRole("dialog")).toBeTruthy();
    await rerender({ locked: false });
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("unmounting_open_dialog_restores_focus", async () => {
    render(DialogHarness, { removable: true });
    const opener = screen.getByRole("button", { name: "Rename" });
    await userEvent.click(opener);
    await userEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });

  it("a_corner_control_stays_beside_the_title_and_the_content_fills_the_rest", async () => {
    await page.viewport(360, 612);
    render(DialogHarness, { filled: true });
    await userEvent.click(screen.getByRole("button", { name: "Look" }));
    const dialog = screen.getByRole("dialog", { name: /A picture/ });
    await Promise.all(dialog.getAnimations().map((a) => a.finished));
    const title = screen.getByRole("heading").getBoundingClientRect();
    const close = screen.getByRole("button", { name: "Close" });
    const content = dialog.querySelector("[data-content]");
    const next = screen.getByRole("button", { name: "Next" });

    expect(document.activeElement).toBe(next);
    expect(close.getBoundingClientRect().top).toBeLessThan(title.bottom);
    expect(close.getBoundingClientRect().left).toBeGreaterThanOrEqual(
      title.right,
    );
    expect(dialog.scrollHeight).toBe(dialog.clientHeight);
    expect(next.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      window.innerHeight,
    );
    expect(content?.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      next.getBoundingClientRect().top,
    );
    expect(await axeViolations(dialog)).toEqual([]);
    await userEvent.click(close);
    expect(screen.queryByRole("dialog")).toBeNull();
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

  for (const placement of ["center", "bottom", "fullscreen"] as const)
    it(`the_keyboard_of_a_phone_covers_no_button: ${placement}`, async () => {
      await page.viewport(390, 700);
      // Safari lays its keyboard over the page, and may move what is seen of it.
      const seen = Object.assign(new EventTarget(), {
        height: 700,
        offsetTop: 0,
        scale: 1,
        width: 390,
      });
      const real = window.visualViewport;
      const show = (height: number, offsetTop: number): void => {
        Object.assign(seen, { height, offsetTop });
        seen.dispatchEvent(new Event("resize"));
      };
      Object.defineProperty(window, "visualViewport", {
        value: seen,
        configurable: true,
      });
      try {
        render(DialogHarness, {
          bottom: placement === "bottom",
          filled: placement === "fullscreen",
        });
        const full = placement === "fullscreen";
        await userEvent.click(
          screen.getByRole("button", { name: full ? "Look" : "Rename" }),
        );
        const dialog = screen.getByRole("dialog");
        await Promise.all(dialog.getAnimations().map((a) => a.finished));
        const before = dialog.getBoundingClientRect();
        const last = screen.getByRole("button", {
          name: full ? "Next" : "Save",
        });
        for (const [height, top] of [
          [300, 0],
          [300, 120],
        ] as const) {
          show(height, top);
          await expect
            .poll(() => last.getBoundingClientRect().bottom)
            .toBeLessThanOrEqual(top + height);
          expect(dialog.getBoundingClientRect().top).toBeGreaterThanOrEqual(
            top,
          );
        }
        // Somebody who looks closer moves the window on purpose.
        Object.assign(seen, { scale: 2, width: 195 });
        show(200, 0);
        expect(last.getBoundingClientRect().bottom).toBeGreaterThan(200);
        Object.assign(seen, { scale: 1, width: 390 });
        show(700, 0);
        await expect
          .poll(() => dialog.getBoundingClientRect().top)
          .toBe(before.top);
      } finally {
        Object.defineProperty(window, "visualViewport", {
          value: real,
          configurable: true,
        });
      }
    });

  it("a_field_and_then_the_buttons_can_be_seen_on_a_phone_held_sideways", async () => {
    await page.viewport(750, 338);
    const seen = Object.assign(new EventTarget(), {
      height: 338,
      offsetTop: 0,
      scale: 1,
      width: 750,
    });
    const real = window.visualViewport;
    Object.defineProperty(window, "visualViewport", {
      value: seen,
      configurable: true,
    });
    try {
      render(DialogHarness);
      await userEvent.click(screen.getByRole("button", { name: "Rename" }));
      const dialog = screen.getByRole("dialog");
      await Promise.all(dialog.getAnimations().map((a) => a.finished));
      const inView = (el: Element): void => {
        const { top, bottom } = el.getBoundingClientRect();
        expect(top).toBeGreaterThanOrEqual(0);
        expect(bottom).toBeLessThanOrEqual(47);
      };
      seen.height = 47;
      seen.dispatchEvent(new Event("resize"));
      const field = screen.getByLabelText("Name");
      expect(document.activeElement).toBe(field);
      await vi.waitFor(() => {
        inView(field);
      });
      dialog.scrollTop = dialog.scrollHeight;
      inView(screen.getByRole("button", { name: "Save" }));
    } finally {
      Object.defineProperty(window, "visualViewport", {
        value: real,
        configurable: true,
      });
    }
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
