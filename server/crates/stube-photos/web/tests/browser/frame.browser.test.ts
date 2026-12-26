import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

interface Tile {
  id: string;
  taken_local: string;
  w: number;
  h: number;
  kind: "photo" | "video";
  favourite: boolean;
  archived: boolean;
  thumbhash: null;
  thumb_v: string;
}

const tile = (n: number, kind: "photo" | "video"): Tile => ({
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

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

/** A library the server filters by `kind`, as it does. */
function start(items: Tile[], route = "/") {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" }, route });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    const kind = url.searchParams.get("kind");
    const shown = items.filter((item) => !kind || item.kind === kind);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          {
            buckets: shown.length
              ? [{ key: "2026-07", count: shown.length, etag: `"b-${kind ?? "all"}"` }]
              : [],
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
  mounted.push(() => {
    void handle.unmount();
  });
  return ctx;
}


const tiles = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')];
const page1 = () => document.querySelector<HTMLElement>("main.photos");
const sidebar = () => document.querySelector<HTMLElement>(".sidebar");
const pills = () => [...document.querySelectorAll<HTMLElement>(".pills label")];

async function openAt(width: number) {
  await page.viewport(width, 844);
  start([tile(1, "photo"), tile(2, "video")]);
  await waitFor(() => {
    expect(tiles()).toHaveLength(2);
  });
}

describe("The Photos frame", () => {
  it("the_first_photo_is_high_on_a_phone", async () => {
    await openAt(390);
    const app = page1()?.getBoundingClientRect();

    expect(sidebar()).toBeNull();
    expect(pills().map((pill) => pill.textContent)).toEqual(["All", "Photos", "Videos", "Favourites", "Archive"]);
    expect(new Set(pills().map((pill) => pill.getBoundingClientRect().top)).size).toBe(1);
    expect((tiles()[0]?.getBoundingClientRect().top ?? 999) - (app?.top ?? 0)).toBeLessThanOrEqual(160);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });

  it("the_sidebar_leaves_with_the_width", async () => {
    await openAt(1440);
    expect(sidebar()?.getBoundingClientRect().width).toBe(216);
    expect(sidebar()?.getBoundingClientRect().height).toBe(page1()?.getBoundingClientRect().height);
    expect(pills()).toHaveLength(3);
    expect(pills()[0]?.getBoundingClientRect().height).toBe(32);
    expect(document.querySelector("header.topbar")?.getBoundingClientRect().height).toBeLessThanOrEqual(58);

    await page.viewport(712, 844);
    await waitFor(() => {
      expect(sidebar()).toBeNull();
    });
  });
});
