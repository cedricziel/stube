import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { fileId } from "../../test/fixtures.ts";
import { filled, notePath, openNotes } from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

const capture = import.meta.env["VITE_CAPTURE"] as string | undefined;
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  delete document.documentElement.dataset["theme"];
  document.body.replaceChildren();
});

describe("The line about a deleted note", () => {
  it.each([
    ["desktop", 980, 600, "light"],
    ["desktop", 980, 600, "dark"],
    ["phone", 390, 760, "light"],
    ["phone", 390, 760, "dark"],
  ] as const)(
    "is_below_the_notes_and_whole (%s %i x %i %s)",
    async (where, width, height, theme) => {
      await page.viewport(width, height);
      document.documentElement.dataset["theme"] = theme;
      document.body.style.margin = "0";
      const app = openNotes(filled(), notePath(fileId(11)));
      app.el.style.blockSize = "100vh";
      app.el.style.background = "var(--surface)";
      app.el.style.color = "var(--ink)";
      cleanup.push(() => app.unmount());
      await page.getByRole("button", { name: "More" }).click();
      const remove = page.getByRole("menuitem", { name: "Delete" });
      await expect.element(remove).toBeVisible();
      if (capture)
        await page.screenshot({
          path: `${capture}/delete-${where}-${theme}-menu.png`,
        });
      await remove.click();
      const undo = page.getByRole("button", { name: "Undo" });
      await expect.element(undo).toHaveFocus();
      await expect
        .element(page.getByRole("treeitem", { name: "Garden" }))
        .not.toBeInTheDocument();
      const list = page.getByRole("tree").element().getBoundingClientRect();
      const line = undo.element().getBoundingClientRect();
      expect(line.top).toBeGreaterThanOrEqual(list.bottom);
      expect(line.bottom).toBeLessThanOrEqual(height);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      if (capture)
        await page.screenshot({
          path: `${capture}/delete-${where}-${theme}.png`,
        });
    },
  );
});
