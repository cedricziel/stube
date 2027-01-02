import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor, within } from "@testing-library/svelte";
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

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  return page.viewport(414, 896);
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
      return Promise.resolve(json({ items: shown() }, `"c${String(version)}"`));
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

describe("Photos bulk state in a real browser", () => {
  it("bulk_favourite_by_keyboard", async () => {
    // Wide enough that the bar keeps Favourite out of "More".
    await page.viewport(1280, 844);
    const ctx = start([tile(1), tile(2), tile(3)]);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight} {ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("2 selected");
    });
    // Back from the grid to the toolbar, whose one tab stop is its action.
    await userEvent.tab({ shift: true });
    // Past the month jump, which stands after the bar on a wide window.
    await userEvent.tab({ shift: true });
    await arrowTo("Favourite");
    const favourite = screen.getByRole("button", { name: "Favourite" });
    await waitFor(() => {
      expect(document.activeElement).toBe(favourite);
    });

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe("Favourited 2 photos");
    });
    // Every selected photo was sent, so select mode ended and the grid has the focus.
    await waitFor(() => {
      expect(document.activeElement).toBe(listbox);
    });
    expect(screen.queryByRole("toolbar")).toBeNull();
    expect(
      screen
        .getByRole("button", { name: "Select" })
        .getAttribute("aria-pressed"),
    ).toBe("false");
    // The list is read again after the write. The tiles stay on screen meanwhile, so the month
    // is loaded only once that read has landed.
    await waitFor(() => {
      expect(options()).toHaveLength(3);
      expect(
        document
          .querySelector('[data-month-key="2026-07"]')
          ?.getAttribute("data-loaded"),
      ).toBe("true");
    });
  });

  it("bulk_archive_by_keyboard_focus_and_status", async () => {
    const first = tile(1);
    await page.viewport(1280, 800);
    const ctx = start([first, tile(2), tile(3)]);
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{ArrowRight} {ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("2 selected");
    });
    // Back from the grid to the toolbar, then along it to Archive.
    await userEvent.tab({ shift: true });
    // Past the month jump, which stands after the bar on a wide window.
    await userEvent.tab({ shift: true });
    await arrowTo("Favourite");
    const favourite = screen.getByRole("button", { name: "Favourite" });
    await waitFor(() => {
      expect(document.activeElement).toBe(favourite);
    });
    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(screen.getByRole("toolbar")).getByRole("button", {
          name: "Archive",
        }),
      );
    });

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe("Archived 2 photos");
    });
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    // The photo before the removed ones takes the active place, and the grid has focus.
    await waitFor(() => {
      expect(listbox.getAttribute("aria-activedescendant")).toBe(
        `asset-${first.id.split(":").at(-1) ?? ""}`,
      );
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(listbox);
    });
    expect(screen.queryByRole("toolbar")).toBeNull();
    expect(
      screen
        .getByRole("button", { name: "Select" })
        .getAttribute("aria-pressed"),
    ).toBe("false");
  });

  it("bulk_unfavourite_all_focuses_the_filter_button", async () => {
    const ctx = start(
      [tile(1), tile(2), tile(3)].map((item) => ({ ...item, favourite: true })),
      "/?view=favourites",
    );
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight} {ArrowRight} {ArrowRight} ");
    await waitFor(() => {
      expect(pageStatus().textContent).toBe("3 selected");
    });
    // Back to the toolbar; on a narrow screen Unfavourite may be in "More".
    await userEvent.tab({ shift: true });
    if (screen.queryByRole("button", { name: "Unfavourite" })) {
      await arrowTo("Unfavourite");
      await userEvent.keyboard("{Enter}");
    } else {
      await userEvent.keyboard("{End}{Enter}");
      await waitFor(() => {
        expect(document.activeElement?.textContent.trim()).toBe("Unfavourite");
      });
      await userEvent.keyboard("{Enter}");
    }

    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toBe("Unfavourited 3 photos");
    });
    // Nothing is left in the view, so the focus goes to the button of the filters.
    await waitFor(() => {
      expect(document.activeElement).toBe(
        screen.getByRole("button", { name: "Filter" }),
      );
    });
    expect(options()).toHaveLength(0);
  });
});
