import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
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
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A library the server filters by `kind`, as it does. */
type Extra = (url: URL) => unknown;

function start(items: Tile[], route = "/", extra: Extra = () => undefined) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    const answer = extra(url);
    if (answer) return Promise.resolve(json(answer, '"e"'));
    const kind = url.searchParams.get("kind");
    const shown = items.filter((item) => !kind || item.kind === kind);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          {
            buckets: shown.length
              ? [
                  {
                    key: "2026-07",
                    count: shown.length,
                    etag: `"b-${kind ?? "all"}"`,
                  },
                ]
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

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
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
    expect(
      (tiles()[0]?.getBoundingClientRect().top ?? 999) - (app?.top ?? 0),
    ).toBeLessThanOrEqual(160);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });

  /** Opens the filters of a narrow window and gives them. */
  async function filters() {
    await userEvent.click(screen.getByRole("button", { name: "Filter" }));
    return waitFor(() => {
      const found = screen.getAllByRole("menuitemradio");
      expect(found).toHaveLength(5);
      return found;
    });
  }

  it("no_filter_is_cut_off_on_a_phone", async () => {
    await openAt(390);

    const found = await filters();
    expect(found.map((item) => item.textContent.trim())).toEqual([
      "All",
      "Photos",
      "Videos",
      "Favourites",
      "Archive",
    ]);
    for (const item of found) {
      const box = item.getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(0);
      expect(box.right).toBeLessThanOrEqual(390);
    }
  });

  it("the_phone_title_names_the_view_and_not_the_app_again", async () => {
    await openAt(390);
    const title = () => document.querySelector("header.topbar h1")?.textContent;
    expect(title()).toBe("Timeline");

    const favourites = (await filters()).find(
      (item) => item.textContent.trim() === "Favourites",
    );
    if (!favourites) throw new Error("no Favourites filter");
    await userEvent.click(favourites);

    await waitFor(() => {
      expect(title()).toBe("Favourites");
    });
  });

  it("the_grid_uses_the_width_of_a_phone", async () => {
    await openAt(390);
    const title = document
      .querySelector("header.topbar h1")
      ?.getBoundingClientRect();
    const month = document.querySelector(".month h2")?.getBoundingClientRect();
    const canvas = document
      .querySelector(".tile-canvas")
      ?.getBoundingClientRect();

    expect(month?.left).toBe(title?.left);
    expect(canvas?.right).toBe(390 - (canvas?.left ?? 0));
  });

  for (const [failed, place] of [
    [0, "below the albums"],
    [1, "above them"],
  ] as const)
    it(`phone_backups_sit_${place.replaceAll(" ", "_")}_on_a_phone`, async () => {
      await page.viewport(390, 844);
      start([], "/albums", (url) => {
        if (url.pathname === "/api/photos/v1/albums")
          return {
            items:
              url.searchParams.get("filter") === "shared"
                ? []
                : [
                    {
                      id: `stube:photos:album:${tile(1, "photo").id.split(":").pop() ?? ""}`,
                      title: "Holiday",
                      description: "",
                      count: 0,
                      cover: null,
                      role: "owner",
                      shared: false,
                      updated_at: "2026-07-12T10:00:00Z",
                    },
                  ],
            next_cursor: null,
          };
        if (url.pathname === "/api/photos/v1/phone-backups")
          return {
            reports: [
              {
                device_id: "a",
                observed_ms: Date.now(),
                last_completed_ms: Date.now(),
                completed: true,
                done: 1,
                failed,
                queued: 0,
                skipped: 0,
                unread_shared: 0,
              },
            ],
          };
        return undefined;
      });
      const text = failed ? "1 of 1 phone needs a look" : "1 phone up to date";
      await waitFor(() => {
        const line = [...document.querySelectorAll<HTMLElement>("button")].find(
          (b) => b.textContent.trim() === text,
        );
        const cover = document.querySelector(".grid .cover");
        const title = document.querySelector(".grid .title");
        if (!line || !cover || !title) throw new Error("not shown yet");
        const box = line.getBoundingClientRect();
        expect(box.left).toBe(title.getBoundingClientRect().left);
        if (failed)
          expect(box.bottom).toBeLessThan(cover.getBoundingClientRect().top);
        else
          expect(box.top).toBeGreaterThan(title.getBoundingClientRect().bottom);
      });
    });

  it("the_sidebar_leaves_with_the_width", async () => {
    await openAt(1440);
    expect(sidebar()?.getBoundingClientRect().width).toBe(216);
    expect(sidebar()?.getBoundingClientRect().height).toBe(
      page1()?.getBoundingClientRect().height,
    );
    expect(pills()).toHaveLength(3);
    expect(pills()[0]?.getBoundingClientRect().height).toBe(32);
    expect(
      document.querySelector("header.topbar")?.getBoundingClientRect().height,
    ).toBeLessThanOrEqual(58);

    await page.viewport(712, 844);
    await waitFor(() => {
      expect(sidebar()).toBeNull();
    });
  });
});
