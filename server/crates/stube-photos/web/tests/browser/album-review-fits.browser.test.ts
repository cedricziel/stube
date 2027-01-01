import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, screen } from "@testing-library/svelte";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { de } from "../../src/texts/de.ts";
import { album, json, open, pageOf } from "../albums-helpers.ts";

afterEach(async () => {
  await page.viewport(414, 896);
});

const show = () =>
  open("/albums", {
    texts: de,
    albums: () => pageOf([album(1)]),
    other: (url) =>
      url.pathname === "/api/photos/v1/album-handoff"
        ? json({
            album: album(1).id,
            expires_at: new Date(Date.now() + 100_000).toISOString(),
          })
        : undefined,
    detail: () => json({ ...album(1), sort: "taken_desc", revision: 1 }),
  });

/** What of these is past the right edge of the box they are in. */
const past = (elements: Iterable<Element>, edge: number) =>
  [...elements].filter(
    (el) =>
      el.checkVisibility() && el.getBoundingClientRect().right > edge + 0.5,
  );

const shownButton = (name: string) =>
  screen
    .queryAllByRole("button", { name })
    .find((button) => button.checkVisibility());

/** The named button, or the entry of the menu that stands for it where the line is narrow. */
async function ask(): Promise<void> {
  await screen.findByRole(
    "button",
    { name: "Weitere Albumaktionen", hidden: true },
    { timeout: 8000 },
  );
  const named = shownButton("Vorschläge des Assistenten prüfen");
  if (named) await fireEvent.click(named);
  else {
    await fireEvent.click(
      screen.getByRole("button", { name: "Weitere Albumaktionen" }),
    );
    await fireEvent.click(
      await screen.findByRole("menuitem", {
        name: "Vorschläge des Assistenten prüfen",
      }),
    );
  }
}

describe("The suggested album on a narrow window", () => {
  it.each([320, 390])(
    "breaks_its_lines_inside_the_dialog_at_%ipx",
    async (width) => {
      await page.viewport(width, 800);
      show();
      await screen.findByText("Album 1", {}, { timeout: 8000 });

      await ask();
      await screen.findByRole(
        "button",
        { name: "Album öffnen" },
        { timeout: 8000 },
      );

      const dialog = screen.getByRole("dialog", { name: "Album prüfen" });
      expect(
        past(
          dialog.querySelectorAll("p, dd"),
          dialog.getBoundingClientRect().right,
        ),
      ).toEqual([]);
      for (const text of dialog.querySelectorAll("p, dd"))
        expect(text.scrollWidth).toBeLessThanOrEqual(text.clientWidth);
    },
  );

  it.each([420, 460, 500, 600, 700])(
    "keeps_the_title_line_inside_the_window_at_%ipx",
    async (width) => {
      await page.viewport(width, 800);
      show();
      await screen.findByText("Album 1", {}, { timeout: 8000 });
      await screen.findByRole(
        "button",
        { name: "Weitere Albumaktionen", hidden: true },
        { timeout: 8000 },
      );

      expect(past(document.querySelectorAll("button"), width)).toEqual([]);
    },
  );
});
