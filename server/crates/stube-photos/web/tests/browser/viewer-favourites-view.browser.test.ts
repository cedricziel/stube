import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number, favourite: boolean, month = "2026-07") => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `${month}-12T10:00:01`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A library whose favourites change as the member unfavourites, answering both views. */
function start(items: ReturnType<typeof tile>[], route: string) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  // The test server has no media. A failed thumbnail is replaced by the unavailable tile.
  const mediaUrl = ctx.api.mediaUrl.bind(ctx.api);
  ctx.api.mediaUrl = (path) =>
    new URL(path, location.origin).pathname.endsWith("/thumbnail/thumb")
      ? "data:image/svg+xml," +
        encodeURIComponent(
          '<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"><rect width="3" height="2"/></svg>',
        )
      : mediaUrl(path);
  let version = 0;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    const shown = () =>
      url.searchParams.get("view") === "favourites"
        ? items.filter((item) => item.favourite)
        : items;
    const monthOf = (item: { taken_local: string }) =>
      item.taken_local.slice(0, 7);
    if (url.pathname === "/api/photos/v1/assets/state") {
      const body = JSON.parse(
        typeof init?.body === "string" ? init.body : "{}",
      ) as {
        assets: string[];
        favourite: boolean;
      };
      for (const item of items)
        if (body.assets.includes(item.id)) item.favourite = body.favourite;
      version += 1;
      return Promise.resolve(
        json(
          { results: body.assets.map((id) => ({ id, status: "updated" })) },
          '"s"',
        ),
      );
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets") {
      const list = shown();
      const keys = [...new Set(list.map(monthOf))].sort().reverse();
      return Promise.resolve(
        json(
          {
            buckets: keys.map((key) => ({
              key,
              count: list.filter((item) => monthOf(item) === key).length,
              etag: `"b${key}${String(version)}"`,
            })),
          },
          `"l${String(version)}"`,
        ),
      );
    }
    const month = /\/buckets\/(\d{4}-\d{2})$/.exec(url.pathname)?.[1];
    if (month)
      return Promise.resolve(
        json(
          { items: shown().filter((item) => monthOf(item) === month) },
          `"c${month}${String(version)}"`,
        ),
      );
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  // The module sizes its element to its parent; the page here has no height, so fix one.
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  return ctx;
}

const options = () => document.querySelectorAll('[role="option"]');

describe("Photos Favourites view in a real browser", () => {
  it("favourites_view_switch_by_keyboard", async () => {
    await page.viewport(1280, 800);
    start([tile(1, true), tile(2, false), tile(3, true)], "/");
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    const favourites = screen.getByRole("button", { name: "Favourites" });
    let tabs = 0;
    while (document.activeElement !== favourites && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(favourites);

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(favourites.getAttribute("aria-current")).toBe("page");
      expect(options()).toHaveLength(2);
    });
  });

  it("favourites_after_deep_scroll_shows_first_tile", async () => {
    await page.viewport(1280, 800);
    // Thirty months, only the newest holds a favourite.
    const months = Array.from(
      { length: 30 },
      (_, n) =>
        `${String(2026 - Math.floor(n / 12))}-${String(12 - (n % 12)).padStart(2, "0")}`,
    );
    start(
      months.map((key, n) => tile(n + 1, n === 0, key)),
      "/",
    );
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(options().length).toBeGreaterThan(0);
    });
    listbox.scrollTop = listbox.scrollHeight;
    await waitFor(() => {
      expect(listbox.scrollTop).toBeGreaterThan(1000);
    });
    const all = screen.getByRole("button", { name: "Favourites" });
    let tabs = 0;
    while (document.activeElement !== all && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(all);

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(options()).toHaveLength(1);
      const first = options()[0];
      expect(first?.id).toBe("asset-00000000-0000-7000-8000-000000000001");
      const image = first?.querySelector<HTMLImageElement>("img.thumbnail");
      if (!first || !image) throw new Error("Missing favourite thumbnail");
      expect(image.complete).toBe(true);
      expect(image.naturalWidth).toBeGreaterThan(0);
      expect(image).toBeVisible();
      expect(image.clientWidth).toBeGreaterThan(0);
      expect(image.clientHeight).toBeGreaterThan(0);
      const rect = first.getBoundingClientRect();
      const frame = screen
        .getByRole("listbox", { name: "Photo timeline" })
        .getBoundingClientRect();
      expect(rect.top).toBeGreaterThanOrEqual(frame.top);
      expect(rect.bottom).toBeLessThanOrEqual(frame.bottom);
    });
  });

  it("unfavourite_last_item_by_keyboard_focuses_view_radio", async () => {
    await page.viewport(1280, 800);
    start([tile(1, true), tile(2, false)], "/?view=favourites");
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    await screen.findByRole("dialog");
    const button = screen.getByRole("button", { name: "Favourite" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    let tabs = 0;
    while (document.activeElement !== button && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(button);

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const checked = screen.getByRole("button", { name: "Favourites" });
    await waitFor(() => {
      expect(document.activeElement).toBe(checked);
    });
    expect(screen.getByText("No favourites yet")).not.toBeNull();
  });
});
