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

describe("The question before a move", () => {
  it.each([
    ["desktop", 980, 600, "light"],
    ["desktop", 980, 600, "dark"],
    ["phone", 390, 760, "light"],
    ["phone", 390, 760, "dark"],
  ] as const)(
    "names_the_notes_and_fits (%s %i x %i %s)",
    async (where, width, height, theme) => {
      await page.viewport(width, height);
      document.documentElement.dataset["theme"] = theme;
      document.body.style.margin = "0";
      const server = filled();
      server.linked.set(fileId(11), [fileId(10), fileId(12)]);
      server.kept.add(fileId(12));
      const app = openNotes(server, notePath(fileId(11)));
      app.el.style.blockSize = "100vh";
      app.el.style.background = "var(--surface)";
      app.el.style.color = "var(--ink)";
      cleanup.push(() => app.unmount());
      const shot = async (name: string): Promise<void> => {
        if (capture)
          await page.screenshot({
            path: `${capture}/move-${where}-${theme}${name}.png`,
          });
      };
      await page.getByRole("button", { name: "More" }).click();
      await page.getByRole("menuitem", { name: "Move" }).click();
      const folder = page.getByRole("combobox", { name: "Folder" });
      await folder.click();
      const option = page.getByRole("option", { name: "Trips" });
      const box = option.element().getBoundingClientRect();
      expect(box.bottom).toBeLessThanOrEqual(height);
      await option.click();
      await expect
        .element(page.getByText("Links in these notes may stop working:"))
        .toBeVisible();
      await shot("");
      await page.getByRole("button", { name: "Move", exact: true }).click();
      const undo = page.getByRole("button", { name: "Undo" });
      await expect.element(undo).toHaveFocus();
      const line = undo.element().getBoundingClientRect();
      expect(line.bottom).toBeLessThanOrEqual(height);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      await shot("-undo");
    },
  );
});
