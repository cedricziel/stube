import { afterEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { formAboveKeyboard } from "../../src/keyboard.ts";
import { iPhone, touchScreen } from "../iphone.ts";

let release: (() => void) | undefined;
afterEach(async () => {
  release?.();
  vi.restoreAllMocks();
  document.body.removeAttribute("style");
  document.body.replaceChildren();
  window.scrollTo(0, 0);
  await page.viewport(360, 740);
});

it("the_room_for_a_keyboard_follows_the_focus_into_another_pane", async () => {
  await page.viewport(750, 400);
  touchScreen();
  document.body.style.margin = "0";
  const pane = (name: string) =>
    `<div id="${name}" style="overflow: auto; height: 100%; flex: 1">
      <form>
        <input aria-label="first" style="display: block" />
        <div style="height: 900px"></div>
        <input aria-label="last" style="display: block" />
        <button type="button">Save</button>
      </form>
    </div>`;
  document.body.innerHTML = `<div id="shell"><section style="display: flex; height: 100%">
    ${pane("one")}${pane("two")}
  </section></div>`;
  const find = (selector: string) => {
    const found = document.querySelector<HTMLElement>(selector);
    if (!found) throw new Error(`no ${selector}`);
    return found;
  };
  const { keyboard } = await iPhone(find("#shell"));
  release = formAboveKeyboard(find("section"));
  const settled = () => new Promise((resolve) => setTimeout(resolve, 100));

  find("#one [aria-label=first]").focus();
  keyboard(180, 0);
  await settled();
  // The keyboard stays as it is.
  const last = find("#two [aria-label=last]");
  last.focus();
  await settled();

  const { top, bottom } = last.getBoundingClientRect();
  expect(top).toBeGreaterThanOrEqual(0);
  expect(bottom).toBeLessThanOrEqual(180);
  find("#two").scrollTop = find("#two").scrollHeight;
  expect(
    find("#two button").getBoundingClientRect().bottom,
  ).toBeLessThanOrEqual(180);
  expect(find("#one").style.paddingBlockEnd).toBe("");
  // Back again, and nothing is left when the keyboard closes.
  find("#one [aria-label=last]").focus();
  await settled();
  expect(
    find("#one [aria-label=last]").getBoundingClientRect().bottom,
  ).toBeLessThanOrEqual(180);
  release();
  release = undefined;
  expect(find("#one").getAttribute("style")).not.toContain("padding");
  expect(find("#two").getAttribute("style")).not.toContain("padding");
});
