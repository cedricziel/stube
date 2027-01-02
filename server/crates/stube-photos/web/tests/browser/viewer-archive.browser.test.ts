import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { pageStatus, viewerStatus } from "../status.ts";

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

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A library whose archived assets leave the timeline once the member archives them. */
function start(items: Tile[]) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  let version = 0;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    const shown = () => items.filter((item) => !item.archived);
    if (url.pathname === "/api/photos/v1/assets/state") {
      const body = JSON.parse(
        typeof init?.body === "string" ? init.body : "{}",
      ) as {
        assets: string[];
        archived?: boolean;
      };
      for (const item of items)
        if (body.assets.includes(item.id) && body.archived !== undefined)
          item.archived = body.archived;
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
      return Promise.resolve(json({ items: shown() }, `"c${String(version)}"`));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
}

const options = () => document.querySelectorAll('[role="option"]');

async function tabTo(target: HTMLElement) {
  let tabs = 0;
  while (document.activeElement !== target && tabs < 12) {
    await userEvent.tab();
    tabs++;
  }
  expect(document.activeElement).toBe(target);
}

describe("Photos Archive in a real browser", () => {
  it("archive_by_keyboard_advances_with_focus_in_dialog", async () => {
    start([tile(1), tile(2), tile(3)]);
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => {
      expect(dialog.textContent).toContain("2 of 3 loaded");
    });
    await tabTo(screen.getByRole("button", { name: "Archive" }));
    const region = viewerStatus();
    expect(region.textContent).toBe("");

    await userEvent.keyboard(" ");

    // The member's own archive took the second photo out: the third is now the second of two.
    await waitFor(() => {
      expect(dialog.textContent).toContain("2 of 2 loaded");
    });
    expect(screen.queryByRole("dialog")).toBe(dialog);
    await waitFor(() => {
      expect(viewerStatus().textContent).toBe("Archived");
    });
    // The region that was there before the change is the one that says it.
    expect(viewerStatus()).toBe(region);
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
  });

  it("archive_last_item_by_keyboard_focuses_the_filter_button", async () => {
    start([tile(1)]);
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    await screen.findByRole("dialog");
    await tabTo(screen.getByRole("button", { name: "Archive" }));
    const region = pageStatus();
    expect(region.textContent).toBe("");

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "Filter" }),
      );
    });
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("Archived");
    });
    expect(pageStatus()).toBe(region);
    expect(screen.getByText("No photos yet")).not.toBeNull();
  });
});
