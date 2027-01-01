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

const tile = (n: number, archived: boolean): Tile => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  archived,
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

/** A library whose lists follow the view, as the server's do, and whose writes change what they list. */
function start(items: Tile[]) {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  let version = 0;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    const shown = () =>
      url.searchParams.get("view") === "archive"
        ? items.filter((item) => item.archived)
        : items.filter((item) => !item.archived);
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

describe("Photos Archive view in a real browser", () => {
  it("archive_view_by_keyboard_and_last_item_focus", async () => {
    // A wide window: the views are in the sidebar.
    await page.viewport(1280, 800);
    start([tile(1, false), tile(2, true), tile(3, false)]);
    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await tabTo(screen.getByRole("button", { name: "Archive" }));

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(
        screen
          .getByRole("button", { name: "Archive" })
          .getAttribute("aria-current"),
      ).toBe("page");
    });
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    expect(options()[0]?.id).toBe(
      `asset-${tile(2, true).id.split(":").at(-1) ?? ""}`,
    );

    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => {
      expect(dialog.textContent).toContain("1 of 1 loaded");
    });
    await tabTo(screen.getByRole("button", { name: "Unarchive" }));
    const region = pageStatus();
    expect(region.textContent).toBe("");

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "Archive" }),
      );
    });
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("Unarchived");
    });
    expect(pageStatus()).toBe(region);
    expect(screen.getByText("Nothing archived")).not.toBeNull();
  });
});
