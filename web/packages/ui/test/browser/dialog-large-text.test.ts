import "@stube/tokens/fonts.css";
import "@stube/tokens/tokens.css";
import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { largeText } from "../large-text.ts";
import LongDialogHarness from "./LongDialogHarness.svelte";

const root = document.documentElement;
beforeEach(async () => {
  root.lang = "de";
  await document.fonts.load('400 15px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  root.lang = "en";
  root.style.fontSize = "";
  root.style.removeProperty("--text-scale");
  await page.viewport(1280, 800);
});

function open(scale: number, body = false, field = false): HTMLElement {
  root.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  render(LongDialogHarness, { body, field });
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

/** A field below the edge of the screen, which has the focus. */
async function fieldOutOfSight(): Promise<HTMLElement> {
  await page.viewport(320, 480);
  const dialog = open(2, false, true);
  const field = screen.getByLabelText("Name");
  expect(document.activeElement).toBe(field);
  expect(dialog.scrollTop).toBe(0);
  expect(field.getBoundingClientRect().top).toBeGreaterThan(480);
  return field;
}

it("typing_brings_the_field_into_view", async () => {
  const field = await fieldOutOfSight();
  await userEvent.keyboard("M");
  await expect
    .poll(() => field.getBoundingClientRect().bottom)
    .toBeLessThanOrEqual(480);
  expect(field).toHaveProperty("value", "M");
});

it("the_phones_keyboard_brings_the_field_into_view", async () => {
  const field = await fieldOutOfSight();
  const seen = window.visualViewport;
  if (!seen) throw new Error("No visual viewport");
  vi.spyOn(seen, "height", "get").mockReturnValue(280);
  seen.dispatchEvent(new Event("resize"));
  await expect
    .poll(() => field.getBoundingClientRect().bottom)
    .toBeLessThanOrEqual(280);
  expect(field.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
});
