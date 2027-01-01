import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import { pageStatus } from "../status.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

interface Tile {
  id: string;
  taken_local: string;
  w: number;
  h: number;
  kind: string;
  favourite: boolean;
  archived: boolean;
  thumbhash: null;
  thumb_v: string;
}

const tile = (n: number): Tile => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  await page.viewport(414, 896);
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A library whose state writes take effect, and whose archived assets leave the timeline. */
function start(items: Tile[], route = "/") {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  let version = 0;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    const view = url.searchParams.get("view");
    const shown = () =>
      items.filter((item) =>
        view === "favourites"
          ? item.favourite
          : view === "archive"
            ? item.archived
            : !item.archived,
      );
    if (url.pathname === "/api/photos/v1/assets/state") {
      const body = JSON.parse(
        typeof init?.body === "string" ? init.body : "{}",
      ) as {
        assets: string[];
        favourite?: boolean;
        archived?: boolean;
      };
      for (const item of items) {
        if (!body.assets.includes(item.id)) continue;
        if (body.favourite !== undefined) item.favourite = body.favourite;
        if (body.archived !== undefined) item.archived = body.archived;
      }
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
      return Promise.resolve(
        json(
          {
            buckets: list.length
              ? [
                  {
                    key: "2026-07",
                    count: list.length,
                    etag: `"b${String(version)}"`,
                  },
                ]
              : [],
          },
          `"l${String(version)}"`,
        ),
      );
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      // After a write the month read takes a while, so the refresh is there to be watched.
      return new Promise((resolve) => {
        setTimeout(
          () => {
            resolve(json({ items: shown() }, `"c${String(version)}"`));
          },
          version > 0 ? 400 : 0,
        );
      });
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  return ctx;
}

const options = () => document.querySelectorAll('[role="option"]');

/** Along the toolbar, one arrow at a time, to the control with this name. */
async function arrowTo(name: string): Promise<void> {
  for (
    let step = 0;
    step < 8 && document.activeElement?.textContent.trim() !== name;
    step += 1
  )
    await userEvent.keyboard("{ArrowRight}");
}

describe("Photos refresh in a real browser", () => {
  it("bulk_favourite_keeps_tiles_during_refresh", async () => {
    // Wide enough that the bar keeps Favourite out of "More".
    await page.viewport(1280, 844);
    const ctx = start([tile(1), tile(2), tile(3)]);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("1 selected");
    });
    await userEvent.tab({ shift: true });
    // Past the month jump, which stands after the bar on a wide window.
    await userEvent.tab({ shift: true });
    await arrowTo("Favourite");
    const favourite = screen.getByRole("button", { name: "Favourite" });
    await waitFor(() => {
      expect(document.activeElement).toBe(favourite);
    });
    // What the grid shows, as often as the browser lets us look, until the refresh is over.
    let fewest = Number.POSITIVE_INFINITY;
    let sawBusy = false;
    const watch = setInterval(() => {
      fewest = Math.min(fewest, options().length);
      if (
        document
          .querySelector('[data-month-key="2026-07"]')
          ?.getAttribute("aria-busy") === "true"
      )
        sawBusy = true;
    }, 5);

    try {
      await userEvent.keyboard("{Enter}");
      await waitFor(() => {
        expect(ctx.calls.toast.at(-1)?.message).toBe("Favourited 1 photo");
      });
      await waitFor(() => {
        expect(sawBusy).toBe(true);
      });
      // The arrows work on the tiles that are shown while the month is read.
      await waitFor(() => {
        expect(document.activeElement).toBe(listbox);
      });
      const before = listbox.getAttribute("aria-activedescendant");
      await userEvent.keyboard("{ArrowRight}");
      expect(listbox.getAttribute("aria-activedescendant")).not.toBe(before);
      await waitFor(() => {
        expect(
          document
            .querySelector('[data-month-key="2026-07"]')
            ?.getAttribute("aria-busy"),
        ).toBeNull();
      });
    } finally {
      clearInterval(watch);
    }

    expect(fewest).toBe(3);
    expect(options()).toHaveLength(3);
  });
});
