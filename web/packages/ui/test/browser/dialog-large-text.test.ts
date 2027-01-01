import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import { largeText } from "../large-text.ts";
import LongDialogHarness from "./LongDialogHarness.svelte";

const root = document.documentElement;
beforeEach(async () => {
  root.lang = "de";
  await document.fonts.load('400 15px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  root.lang = "en";
  root.style.fontSize = "";
  root.style.removeProperty("--text-scale");
  await page.viewport(1280, 800);
});

function open(scale: number, body = false): HTMLElement {
  root.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  render(LongDialogHarness, { body });
  return screen.getByRole("dialog");
}

it("a_question_taller_than_the_screen_starts_with_what_it_is_about", async () => {
  await page.viewport(320, 480);
  const dialog = open(2);
  expect(dialog.scrollHeight).toBeGreaterThan(dialog.clientHeight);
  expect(dialog.scrollTop).toBe(0);
  const title = screen.getByRole("heading").getBoundingClientRect();
  expect(title.top).toBeGreaterThanOrEqual(0);
  expect(title.bottom).toBeLessThanOrEqual(480);
  // The safe answer still has the focus.
  expect(document.activeElement?.textContent.trim()).toBe("Abbrechen");
});

it.each([1, 1.5, 2])(
  "large_text_leaves_the_dialog_its_width_at_%s",
  async (scale) => {
    await page.viewport(320, 640);
    const dialog = open(scale, true);
    // The space beside it does not grow with the text.
    expect(dialog.getBoundingClientRect().width).toBe(284);
    const inner = dialog.getBoundingClientRect().right - 24;
    for (const text of dialog.querySelectorAll("h2, p")) {
      const range = document.createRange();
      range.selectNodeContents(text);
      expect(
        range.getBoundingClientRect().right,
        text.textContent,
      ).toBeLessThanOrEqual(inner + 1);
    }
    expect(dialog.scrollWidth).toBe(dialog.clientWidth);
  },
);
