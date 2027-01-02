import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { fileId } from "../../test/fixtures.ts";
import { filled, notePath, openNotes } from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";
import "../../src/SaveHistory.svelte";
import "../../src/SavedText.svelte";

const capture = import.meta.env["VITE_CAPTURE"] as string | undefined;
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  delete document.documentElement.dataset["theme"];
  document.body.replaceChildren();
});

/** A picture once nothing moves any more. */
async function shot(name: string): Promise<void> {
  if (!capture) return;
  await Promise.all(
    document.getAnimations().map((one) => one.finished.catch(() => undefined)),
  );
  const inside = [...document.querySelectorAll("*")].flatMap(
    (one) => one.shadowRoot?.getAnimations() ?? [],
  );
  await Promise.all(inside.map((one) => one.finished.catch(() => undefined)));
  await page.screenshot({ path: `${capture}/versions-${name}.png` });
}

describe("The versions of a note", () => {
  it.each([
    ["desktop", 980, 600, "light"],
    ["desktop", 980, 600, "dark"],
    ["phone", 390, 760, "light"],
    ["phone", 390, 760, "dark"],
  ] as const)(
    "are_listed_and_fit (%s %i x %i %s)",
    async (where, width, height, theme) => {
      await page.viewport(width, height);
      document.documentElement.dataset["theme"] = theme;
      document.body.style.margin = "0";
      const server = filled();
      const garden = server.files.get(fileId(11));
      if (garden) garden.version = 4;
      server.earlier.set(fileId(11), [
        { text: "Beans in May, peas in June", version: 3 },
        {
          text: "# Beans\n\nIn **April**:\n\n- [x] Buy seeds\n- [ ] Dig the bed\n\nSow them when the ground is warm.",
          version: 2,
        },
        { text: "Beans", version: 1 },
      ]);
      const app = openNotes(server, notePath(fileId(11)));
      app.el.style.blockSize = "100vh";
      app.el.style.background = "var(--surface)";
      app.el.style.color = "var(--ink)";
      cleanup.push(() => app.unmount());
      await page.getByRole("button", { name: "More" }).click();
      await page.getByRole("menuitem", { name: "Versions" }).click();
      await expect
        .element(page.getByRole("list", { name: "Versions" }))
        .toBeVisible();
      const close = page
        .getByRole("button", { name: "Close" })
        .element()
        .getBoundingClientRect();
      expect(close.bottom).toBeLessThanOrEqual(height);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      await shot(`${where}-${theme}`);
      await page.getByRole("button", { name: /^Show: Saved Dec 2,/ }).click();
      await expect
        .element(page.getByRole("dialog", { name: /^Saved Dec 2,/ }))
        .toBeVisible();
      await expect
        .element(page.getByRole("region", { name: "Text of this version" }))
        .toBeVisible();
      const restore = page
        .getByRole("button", { name: "Restore" })
        .element()
        .getBoundingClientRect();
      expect(restore.bottom).toBeLessThanOrEqual(height);
      await shot(`${where}-${theme}-ask`);
      await page.getByRole("button", { name: "Back" }).click();
      await expect
        .element(page.getByRole("button", { name: /^Show: Saved Dec 2,/ }))
        .toHaveFocus();
    },
  );

  it.each([
    [320, 568],
    [640, 360],
    [980, 600],
  ])(
    "a_long_text_scrolls_and_restore_stays_in_sight (%i x %i)",
    async (width, height) => {
      await page.viewport(width, height);
      document.body.style.margin = "0";
      const server = filled();
      const garden = server.files.get(fileId(11));
      if (garden) garden.version = 2;
      const text = Array.from(
        { length: 200 },
        (_, n) => `Line ${String(n)} about the beans`,
      ).join("\n\n");
      server.earlier.set(fileId(11), [{ text, version: 1 }]);
      const app = openNotes(server, notePath(fileId(11)));
      app.el.style.blockSize = "100vh";
      cleanup.push(() => app.unmount());
      await page.getByRole("button", { name: "More" }).click();
      await page.getByRole("menuitem", { name: "Versions" }).click();
      await page.getByRole("button", { name: /^Show: Saved Dec 1,/ }).click();
      const area = page.getByRole("region", { name: "Text of this version" });
      await expect.element(area).toBeVisible();
      const box = area.element();
      expect(box.scrollHeight).toBeGreaterThan(box.clientHeight);
      expect(box.clientHeight).toBeGreaterThanOrEqual(60);
      const inSight = (): void => {
        for (const name of ["Restore", "Back"]) {
          const { top, bottom } = page
            .getByRole("button", { name, exact: true })
            .element()
            .getBoundingClientRect();
          expect(top).toBeGreaterThanOrEqual(0);
          expect(bottom).toBeLessThanOrEqual(height);
        }
      };
      inSight();
      box.scrollTop = box.scrollHeight;
      await expect
        .element(page.getByText("Line 199 about the beans"))
        .toBeInViewport();
      inSight();
    },
  );
});
