import { describe, expect, it } from "vitest";

const sources = import.meta.glob<string>("../src/**/*.svelte", {
  eager: true,
  query: "?raw",
  import: "default",
});

/** Paragraphs that stay small: a hint under an input, a status and a date. */
const small = [
  "../src/Export.svelte: role=status",
  "../src/admin/Search.svelte: t.search.languageAdvice",
  "../src/admin/Search.svelte: role=status",
  "../src/settings/Tokens.svelte: t.tokens.expiresAt",
];

describe("sentences that explain", () => {
  it("are_body_text", () => {
    const found = Object.entries(sources).flatMap(([file, source]) =>
      [
        ...source.matchAll(
          /<p class="type-meta[^"]*"([^>]*)>\s*\{?#?([\w.]+)/g,
        ),
      ].map(
        ([, attributes, first]) =>
          `${file}: ${attributes?.includes("status") ? "role=status" : String(first)}`,
      ),
    );
    expect(found.sort()).toEqual(small.sort());
  });
});
