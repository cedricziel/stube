import { cleanup, screen, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { afterEach, beforeEach, expect, test } from "vitest";
import "../../../packages/tokens/dist/fonts.css";
import "../../../packages/tokens/dist/tokens.css";
import "../../../packages/tokens/dist/typography.css";
import { largeText } from "../../../packages/ui/test/large-text.ts";
import { loadAdminTexts } from "../../src/texts/admin/index.ts";
import { loadTexts } from "../../src/texts/index.ts";
import { openAdmin, storage } from "../admin/fixtures.ts";

beforeEach(async () => {
  await loadTexts("de");
  await loadAdminTexts("de");
  await document.fonts.load('400 16px "Atkinson Hyperlegible Next"');
  await document.fonts.load('600 16px "Atkinson Hyperlegible Next"');
});
afterEach(async () => {
  cleanup();
  await loadTexts("en");
  await loadAdminTexts("en");
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
  document.documentElement.lang = "en";
});

/** A section of Admin in German, in a browser whose font is `scale` times as large. */
async function open(route: string, width: number, scale: number) {
  await page.viewport(width, 1700);
  document.body.style.margin = "0";
  document.documentElement.lang = "de";
  document.documentElement.style.fontSize = `${String(16 * scale)}px`;
  largeText(scale);
  const { el } = openAdmin({
    route,
    session: { role: "owner", locale: "de" },
    api: {
      "GET /api/v1/household": { id: "h", name: "Home" },
      "GET /api/v1/me": { instance_admin: true },
      ...storage,
      "GET /api/v1/household/invitations": { items: [] },
      "GET /api/v1/system/backup": {
        backup: null,
        alert: null,
        last_update: null,
      },
      "GET /api/v1/household/modules": {
        items: [
          {
            id: "notes",
            name: "Notes",
            version: "1",
            enabled: false,
            protocols: [],
          },
        ],
      },
      "GET /api/v1/household/join-rules": { items: [], providers: [] },
      "GET /api/v1/household/audit/recoveries": { items: [] },
      "GET /api/v1/search/settings": { language: "simple" },
      "GET /.well-known/stube": { search: { languages: ["german"] } },
    },
  });
  el.style.cssText = `width: ${String(width)}px; height: 1700px`;
  return el;
}

/**
 * The words in `section` that are on more than one line though they fit in one. Very long ones may
 * break between syllables.
 */
function broken(section: Element) {
  const texts = document.createTreeWalker(section, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  const found: string[] = [];
  while (texts.nextNode()) {
    const text = texts.currentNode;
    for (const { 0: word, index } of (text.textContent ?? "").matchAll(
      /\S+/gu,
    )) {
      range.setStart(text, index);
      range.setEnd(text, index + word.length);
      // A word that starts a line can have an empty box at the end of the line before.
      const boxes = [...range.getClientRects()].filter((b) => b.width > 1);
      const lines = new Set(boxes.map((b) => b.top)).size;
      const width = boxes.reduce((sum, b) => sum + b.width, 0);
      let block = text.parentElement;
      while (block && getComputedStyle(block).display === "inline")
        block = block.parentElement;
      if (lines > 1 && width <= (block?.clientWidth ?? 0) && word.length < 16)
        found.push(word);
    }
  }
  return found;
}

test.each([
  [320, 1, 2],
  [320, 1.5, 1],
  [320, 2, 1],
  [1000, 1, 3],
  [1000, 2, 3],
])(
  "storage_keeps_its_words_whole_at_%s_px_and_text_times_%s",
  async (width, scale, columns) => {
    const el = await open("/storage", width, scale);
    await screen.findByText("Ada Lovelace");
    // The page first measures how wide it is.
    await waitFor(() => {
      expect(el.querySelector(".frame.single") !== null).toBe(
        width < 720 * scale,
      );
    });
    const content = el.querySelector(".content");
    if (!content) throw new Error("No content");
    expect(broken(content)).toEqual([]);
    const lefts = [...content.querySelectorAll(".stat")].map(
      (stat) => stat.getBoundingClientRect().left,
    );
    expect(lefts).toHaveLength(3);
    expect(new Set(lefts).size).toBe(columns);
  },
);

test.each([
  [719, 1, true],
  [720, 1, false],
  [740, 1.5, true],
  [740, 2, true],
  [1000, 2, true],
  [1500, 2, false],
])(
  "at_%s_px_and_text_times_%s_a_section_has_the_window_alone_%s",
  async (width, scale, alone) => {
    const el = await open("/invitations", width, scale);
    const content = await waitFor(() => {
      expect(el.querySelector(".frame.single") !== null).toBe(alone);
      const found = el.querySelector(".content");
      if (!found?.querySelector(".card")) throw new Error("No card");
      return found;
    });
    expect(broken(content)).toEqual([]);
  },
);

test.each([1, 2])(
  "the_language_of_the_search_keeps_off_its_border_at_text_times_%s",
  async (scale) => {
    await open("/search", 320, scale);
    const choice = await screen.findByRole("combobox");
    await waitFor(() => {
      expect(choice.textContent).toContain("Englisch");
    });
    const range = document.createRange();
    const words = choice.querySelector("span");
    if (!words) throw new Error("No words");
    range.selectNodeContents(words);
    const text = range.getBoundingClientRect();
    const box = choice.getBoundingClientRect();
    expect(text.top).toBeGreaterThanOrEqual(box.top + 4);
    expect(text.bottom).toBeLessThanOrEqual(box.bottom - 4);
    expect(text.right).toBeLessThanOrEqual(box.right);
  },
);

test.each([
  "/members",
  "/invitations",
  "/overview",
  "/storage",
  "/data",
  "/apps",
  "/search",
  "/sign-in",
])(
  "the_section_%s_fits_a_small_phone_with_text_of_twice_the_size",
  async (route) => {
    const el = await open(route, 320, 2);
    const content = await waitFor(() => {
      expect(el.querySelector(".frame.single")).not.toBeNull();
      const found = el.querySelector(".content");
      if (!found?.querySelector(".card")) throw new Error("No card");
      return found;
    });
    expect(broken(content)).toEqual([]);
    for (const part of content.querySelectorAll("*")) {
      const box = part.getBoundingClientRect();
      if (box.width > 1)
        expect(box.right, part.outerHTML).toBeLessThanOrEqual(320);
    }
  },
);
