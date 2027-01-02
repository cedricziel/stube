import { screen, within } from "@testing-library/dom";
import { cleanup, render } from "@testing-library/svelte";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import "../../../../../../web/packages/tokens/dist/fonts.css";
import { pathId } from "../../src/api.ts";
import { texts } from "../../src/texts/de.ts";
import Viewer from "../../src/Viewer.svelte";
import { fileId, filesContext, node } from "../../test/fixtures.ts";
import WithTexts from "../../test/WithTexts.svelte";
import { largeText } from "../../../../../../web/packages/ui/test/large-text.ts";
// Loaded here, not while a test waits for it.
import "../../src/LetterView.svelte";
import "../../src/PdfView.svelte";
import "../../src/document-text.ts";
import "../../src/texts/de.ts";

afterEach(() => {
  cleanup();
  document.documentElement.removeAttribute("style");
});

it("a_table_keeps_its_name_and_its_buttons_on_a_small_phone_in_german", async () => {
  await page.viewport(320, 640);
  document.body.style.margin = "0";
  const costs = node(fileId(1), "Kosten.csv", { media_type: "text/csv" });
  const ctx = filesContext({
    api: {
      [`GET /api/files/v1/nodes/${pathId(costs.id)}`]: costs,
      [`GET /api/files/v1/files/${pathId(costs.id)}/content?disposition=inline`]:
        () => new Response("Posten;Betrag\nMiete;950\n"),
    },
  });
  const given = { ctx, id: costs.id, onclose: () => undefined };
  render(WithTexts, { texts, shows: Viewer, given } as never);

  const buttons = ["Vorschau schließen", "Quelltext", "Herunterladen"];
  await screen.findByRole("button", { name: "Quelltext" });
  for (const name of buttons) {
    const { left, right } = screen
      .getByRole("button", { name })
      .getBoundingClientRect();
    expect(left).toBeGreaterThanOrEqual(0);
    expect(right).toBeLessThanOrEqual(320);
  }
  const name = document.querySelector(".name");
  expect(name?.textContent).toBe("Kosten.csv");
  expect(name?.scrollWidth).toBeLessThanOrEqual(name?.clientWidth ?? 0);
});

const LONG = "Mietvertrag Gartenstraße 12";
it.each([
  ["a_file", `${LONG}.bin`, "application/octet-stream", {}],
  ["a_letter", `${LONG}.txt`, "text/plain", {}],
  ["a_pdf", `${LONG}.pdf`, "application/pdf", {}],
  [
    "a_shared_file",
    `${LONG}.bin`,
    "application/octet-stream",
    { onclose: undefined },
  ],
])(
  "%s_shows_enough_of_its_name_on_a_small_phone",
  async (_, name, type, more) => {
    await page.viewport(320, 640);
    document.body.style.cssText = "margin: 0; font: var(--type-body)";
    const file = node(fileId(2), name, { media_type: type, size: 482_000 });
    const content = `GET /api/files/v1/files/${pathId(file.id)}/content?disposition=inline`;
    const ctx = filesContext({
      api: {
        [`GET /api/files/v1/nodes/${pathId(file.id)}`]: file,
        [content]: () => new Response("Hallo"),
      },
    });
    const given = { ctx, id: file.id, onclose: () => undefined, ...more };
    render(WithTexts, { texts, shows: Viewer, given } as never);

    const shown = await screen.findByText(name, { selector: ".name" });
    const bar = shown.closest<HTMLElement>(".bar");
    if (!bar) throw new Error("No bar");
    await within(bar).findByRole("button", { name: "Herunterladen" });
    await document.fonts.ready;
    expect(document.fonts.check(getComputedStyle(shown).font)).toBe(true);
    const letters = document.createRange();
    letters.selectNodeContents(shown);
    const each = letters.getBoundingClientRect().width / name.length;
    expect(shown.clientWidth / each).toBeGreaterThanOrEqual(10);
    expect(bar.scrollWidth).toBe(bar.clientWidth);
    expect(screen.getByText("482 kB").checkVisibility()).toBe(false);
    await page.viewport(800, 640);
    expect(screen.getByText("482 kB").checkVisibility()).toBe(true);
  },
);

it.each([
  ["a_shared_file", { onclose: undefined }],
  ["a_preview", {}],
])("%s_keeps_its_name_beside_a_large_download_button", async (_, more) => {
  await page.viewport(320, 640);
  document.body.style.cssText = "margin: 0; font: var(--type-body)";
  largeText();
  const file = node(fileId(3), "Altstadt.bin", {
    media_type: "application/octet-stream",
  });
  const ctx = filesContext({
    api: { [`GET /api/files/v1/nodes/${pathId(file.id)}`]: file },
  });
  const given = { ctx, id: file.id, onclose: () => undefined, ...more };
  render(WithTexts, { texts, shows: Viewer, given } as never);

  const shown = await screen.findByText(file.name, { selector: ".name" });
  await document.fonts.ready;
  const button = screen.getByRole("button", { name: "Herunterladen" });
  expect(shown.scrollWidth).toBeLessThanOrEqual(shown.clientWidth);
  expect(shown.clientWidth).toBeGreaterThan(100);
  const { right } = button.getBoundingClientRect();
  expect(right).toBeLessThanOrEqual(320);
  // Beside each other again once there is room.
  await page.viewport(800, 640);
  expect(button.getBoundingClientRect().top).toBeLessThan(
    shown.getBoundingClientRect().bottom,
  );
});
