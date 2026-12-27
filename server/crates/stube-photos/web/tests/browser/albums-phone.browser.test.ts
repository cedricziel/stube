import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:${String(Math.floor(n / 60)).padStart(2, "0")}:${String(n % 60).padStart(2, "0")}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const album = (n: number) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag: '"x"' } });

/** Opens this route at this width: `tiles` photos in one month and two pages of albums. */
async function openAt(width: number, route = "/", tiles = 60) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" }, route });
  const requests: string[] = [];
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    // The switch's number reads the shared list beside every visit; these tests are about the own one.
    // The sidebar's reads, in the largest pages, are not the ones counted here.
    if (url.searchParams.has("limit")) return Promise.resolve(new Response('{"items":[],"next_cursor":null}'));
    if (url.searchParams.get("filter") === "shared") return Promise.resolve(json({ items: [], next_cursor: null }));
    requests.push(url.pathname);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [{ key: "2026-07", count: tiles, etag: '"b"' }] }));
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: Array.from({ length: tiles }, (_, n) => tile(n + 1)) }));
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        url.searchParams.get("cursor") === "c2"
          ? json({ items: [album(3), album(4)], next_cursor: null })
          : json({ items: [album(1), album(2)], next_cursor: "c2" }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  return { ctx, element, requests };
}

const sections = () => document.querySelectorAll<HTMLElement>('nav[aria-label="Photos sections"]');
const navEl = (): HTMLElement => {
  const [only, ...rest] = sections();
  if (!only || rest.length > 0) throw new Error("expected exactly one section navigation");
  return only;
};
const navButton = (label: string) =>
  [...navEl().querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent.trim() === label);
const options = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')];
const grid = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>('[aria-label="Photo timeline"]');
  if (!found) throw new Error("expected the grid");
  return found;
};
const albumRequests = (requests: string[]) => requests.filter((path) => path === "/api/photos/v1/albums");

describe("Photos tabs at phone width", () => {
  it("bottom_tabs_at_390px", async () => {
    const { element } = await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    const host = element.getBoundingClientRect();

    const nav = navEl().getBoundingClientRect();
    expect(nav.bottom).toBeCloseTo(host.bottom, 0);
    expect(nav.top).toBeGreaterThan(host.top + host.height / 2);
    expect(navButton("Timeline")?.getAttribute("aria-current")).toBe("page");
    for (const button of navEl().querySelectorAll("button")) {
      expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    }

    await page.viewport(1280, 844);
    await waitFor(() => {
      expect(navEl().getBoundingClientRect().top).toBeLessThan(host.top + 100);
    });
  });

  it("tabs_do_not_cover_scrubber_or_last_row", async () => {
    await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    const top = navEl().getBoundingClientRect().top;
    const slider = document.querySelector<HTMLElement>('.rail input[type="range"]');
    expect(slider).not.toBeNull();
    expect(slider?.getBoundingClientRect().bottom).toBeLessThanOrEqual(top + 0.5);
    expect(grid().getBoundingClientRect().bottom).toBeLessThanOrEqual(top + 0.5);

    grid().scrollTop = grid().scrollHeight;
    await waitFor(() => {
      expect(options().at(-1)?.getAttribute("aria-label")).toContain("10:01");
    });
    const last = options().at(-1)?.getBoundingClientRect();
    expect(last?.bottom).toBeLessThanOrEqual(top + 0.5);
    expect(last?.top).toBeGreaterThanOrEqual(grid().getBoundingClientRect().top);
  });

  it("switching_tabs_keeps_timeline_position", async () => {
    await openAt(390);
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    grid().scrollTop = 300;
    await waitFor(() => {
      expect(grid().scrollTop).toBe(300);
    });
    const active = grid().getAttribute("aria-activedescendant");

    await userEvent.click(page.getByRole("button", { name: "Albums" }));
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.click(page.getByRole("button", { name: "Timeline" }));

    await waitFor(() => {
      expect(grid().getBoundingClientRect().height).toBeGreaterThan(0);
    });
    expect(grid().scrollTop).toBe(300);
    expect(grid().getAttribute("aria-activedescendant")).toBe(active);
    expect(options().length).toBeGreaterThan(0);
  });

  it("resize_across_compact_keeps_albums", async () => {
    const { element, requests } = await openAt(1280, "/albums");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    await userEvent.click(page.getByRole("button", { name: "Show more albums" }));
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    expect(albumRequests(requests)).toHaveLength(2);
    const host = element.getBoundingClientRect();
    const atTop = () => navEl().getBoundingClientRect().top < host.top + 100;

    // Focus on the navigation moves to the same item in the other variant.
    navButton("All albums")?.focus();
    await page.viewport(390, 844);
    await waitFor(() => {
      expect(atTop()).toBe(false);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(navButton("Albums"));
    });
    expect(navButton("Albums")?.getAttribute("aria-current")).toBe("page");
    expect(navButton("Timeline")?.getAttribute("aria-current")).toBeNull();
    for (const title of ["Album 1", "Album 2", "Album 3", "Album 4"]) expect(document.body.textContent).toContain(title);
    expect(albumRequests(requests)).toHaveLength(2);

    // Focus elsewhere stays where it was.
    const heading = document.querySelector<HTMLElement>("[data-albums-heading]");
    heading?.focus();
    await page.viewport(1280, 844);
    await waitFor(() => {
      expect(atTop()).toBe(true);
    });
    expect(document.activeElement).toBe(heading);
    expect(navButton("All albums")?.getAttribute("aria-current")).toBe("page");
    expect(albumRequests(requests)).toHaveLength(2);
    expect(document.body.textContent).toContain("Album 4");
  });
});
