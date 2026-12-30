import { afterEach, describe, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { fileId } from "../../test/fixtures.ts";
import { filled, notePath, openNotes } from "../../test/notes-server.ts";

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
  await Promise.all(document.getAnimations().map((one) => one.finished.catch(() => undefined)));
  const inside = [...document.querySelectorAll("*")].flatMap((one) => one.shadowRoot?.getAnimations() ?? []);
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
        { text: "Beans in April", version: 2 },
        { text: "Beans", version: 1 },
      ]);
      const app = openNotes(server, notePath(fileId(11)));
      app.el.style.blockSize = "100vh";
      app.el.style.background = "var(--surface)";
      app.el.style.color = "var(--ink)";
      cleanup.push(() => app.unmount());
      await page.getByRole("button", { name: "More" }).click();
      await page.getByRole("menuitem", { name: "Versions" }).click();
      await expect.element(page.getByRole("list", { name: "Versions" })).toBeVisible();
      const close = page.getByRole("button", { name: "Close" }).element().getBoundingClientRect();
      expect(close.bottom).toBeLessThanOrEqual(height);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      await shot(`${where}-${theme}`);
      await page.getByRole("button", { name: /^Restore: Saved Dec 2,/ }).click();
      await expect.element(page.getByRole("dialog", { name: "Restore this version?" })).toBeVisible();
      await shot(`${where}-${theme}-ask`);
    },
  );
});
