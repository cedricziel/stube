import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const UUID = "00000000-0000-7000-8000-000000000001";
const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";
const id = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** Sam's album of six photos, the odd ones added by the caller, who may add to it. */
async function openAlbum(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(ALBUM)}`,
  });
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === `/api/photos/v1/albums/${UUID}/assets`)
      return Promise.resolve(
        json({
          items: [1, 2, 3, 4, 5, 6].map((n) => ({
            id: id(n),
            taken_local: `2026-07-${String(10 + n)} 10:00:00.0`,
            w: 320,
            h: 240,
            kind: "photo",
            favourite: false,
            archived: false,
            has_motion: false,
            thumbhash: null,
            thumb_v: "1",
            added_by:
              n % 2 === 1
                ? "stube:core:account:00000000-0000-7000-8000-000000000001"
                : SAM,
          })),
          next_cursor: null,
        }),
      );
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: ALBUM,
          title: "Summer at the lake",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "contributor",
          owner: SAM,
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({ items: [], next_cursor: null }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const bar = () =>
  document.querySelector<HTMLElement>(
    '[role="toolbar"][aria-label="Selection"]',
  );
const named = (name: string): HTMLButtonElement | undefined =>
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(
    (b) => (b.getAttribute("aria-label") ?? b.textContent.trim()) === name,
  );
const inside = (node: Element | null | undefined) => {
  if (!node) throw new Error("not shown");
  const box = node.getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(0);
  expect(box.right).toBeLessThanOrEqual(window.innerWidth);
};
const tap = async (n: number) => {
  const tile = tiles()[n];
  if (!tile) throw new Error(`no photo ${String(n)}`);
  await userEvent.click(tile);
};

describe.each([
  ["phone 320", 320],
  ["phone 390", 390],
  ["desktop 1440", 1440],
])("Acting on picked photos of an album at %s", (_, width) => {
  it("fits_its_actions_and_its_reason_and_picking_moves_no_photo", async () => {
    await openAlbum(width);
    await waitFor(() => {
      expect(tiles()).toHaveLength(6);
    });
    const select = named("Select");
    if (!select) throw new Error("no Select");
    await userEvent.click(select);
    await tap(0);
    await waitFor(() => {
      expect(bar()).not.toBeNull();
    });
    const top = tiles()[0]?.getBoundingClientRect().top;

    await tap(1);

    await waitFor(() => {
      expect(
        document.querySelector("[data-selection-reason]")?.textContent.trim(),
      ).not.toBe("");
    });
    expect(tiles()[0]?.getBoundingClientRect().top).toBe(top);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      window.innerWidth,
    );
    inside(bar());
    inside(document.querySelector("[data-selection-reason]"));
    const reason = document.querySelector<HTMLElement>(
      "[data-selection-reason]",
    );
    if (!reason) throw new Error("no reason");
    const line = Number.parseFloat(getComputedStyle(reason).lineHeight);
    if (width >= 390)
      expect(reason.getBoundingClientRect().height).toBeLessThan(line * 1.5);
    await waitFor(() => {
      inside(named("Download"));
    });
    expect(named("Add to album") ?? named("More")).toBeDefined();
  });
});
