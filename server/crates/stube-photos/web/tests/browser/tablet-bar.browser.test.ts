import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
// The real font: a fallback is narrower or wider, and the lines break elsewhere.
import "../../../../../../web/packages/tokens/dist/fonts.css";

const tile = (n: number, kind: "photo" | "video") => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind,
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});
const ITEMS = Array.from({ length: 9 }, (_, n) =>
  tile(n + 1, n % 4 === 1 ? "video" : "photo"),
);
const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A member who may upload, in German, whose words are the longest. */
async function openAt(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
    session: { kind: "user", role: "member", locale: "de" },
  });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    const kind = url.searchParams.get("kind");
    const shown = ITEMS.filter((item) => !kind || item.kind === kind);
    if (url.pathname === "/api/photos/v1/status")
      return Promise.resolve(
        json({ intelligence: { faces: { enabled: true } } }, '"s"'),
      );
    if (url.pathname === "/api/files/v1/spaces")
      return Promise.resolve(
        json(
          {
            items: [{ id: "s1", kind: "home", root: "stube:files:folder:f1" }],
          },
          '"h"',
        ),
      );
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(
        json({ items: [{ id: "h1", current: true }] }, '"o"'),
      );
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(json({ items: [], next_cursor: null }, '"a"'));
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          {
            buckets: [
              {
                key: "2026-07",
                count: shown.length,
                etag: `"b-${kind ?? "all"}"`,
              },
            ],
          },
          `"l-${kind ?? "all"}"`,
        ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: shown }, `"c-${kind ?? "all"}"`));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(screen.getAllByRole("option").length).toBeGreaterThan(0);
    expect(screen.getByRole("slider")).toBeDefined();
    expect(screen.getByRole("button", { name: "Hochladen" })).toBeDefined();
  });
  await document.fonts.load('16px "Atkinson Hyperlegible Next"');
  await document.fonts.ready;
}

/** The lines that the title, the chips, the month slider and the buttons take up. */
function lines(): number {
  const parts = [
    ...document.querySelectorAll<HTMLElement>(
      "header.topbar :is(h1, .pills, .scrubber, .buttons)",
    ),
  ]
    .map((part) => part.getBoundingClientRect())
    .sort((a, b) => a.top - b.top);
  let count = 0;
  let bottom = 0;
  for (const box of parts) {
    if (box.top + box.height / 2 >= bottom) count += 1;
    bottom = Math.max(bottom, box.bottom);
  }
  return count;
}

describe("The bar of a tablet", () => {
  // The sidebar takes its share, so the bar has least room just above the phone layout.
  for (const width of [721, 734, 766, 768, 900])
    it(`takes_two_lines_at_${String(width)}_px`, async () => {
      await openAt(width);

      expect(
        [...document.fonts].some(
          (face) =>
            face.family.includes("Atkinson") && face.status === "loaded",
        ),
      ).toBe(true);
      await expect.poll(lines).toBe(2);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
      // Still long enough to drag from month to month.
      expect(
        screen.getByRole("slider").getBoundingClientRect().width,
      ).toBeGreaterThanOrEqual(64);
    });
});
