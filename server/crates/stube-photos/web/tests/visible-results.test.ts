import { beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import {
  grid,
  held,
  server as albumServer,
  settle,
} from "./album-remove-helpers.ts";
import {
  picked,
  removeSelected,
  select,
  tile,
} from "./album-remove-selection-helpers.ts";
import { asset, json, open, photo, problem } from "./albums-helpers.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import { pageStatus, recordStatus } from "./status.ts";

beforeAll(() => {
  polyfillDialog();
  // jsdom draws no popovers; the item menu is one.
  Object.assign(HTMLElement.prototype, {
    showPopover: () => undefined,
    hidePopover: () => undefined,
  });
});

const note = () =>
  document.querySelector("[data-selection-note]")?.textContent ?? "";
const toasts = (app: {
  ctx: { calls: { toast: readonly { message: string }[] } };
}) => app.ctx.calls.toast.map((toast) => toast.message);

/** A library of two photos; `state` answers the state writes. */
function library(state: (assets: readonly string[]) => Response) {
  return open("/", {
    timeline: (url) =>
      url.pathname.endsWith("/buckets")
        ? json({ buckets: [{ key: "2026-07", count: 2, etag: '"a"' }] })
        : json({ items: [photo(1), photo(2)] }),
    other: (url, init) => {
      if (
        url.pathname !== "/api/photos/v1/assets/state" ||
        init?.method !== "POST"
      )
        return undefined;
      return state(
        (JSON.parse(init.body as string) as { assets: string[] }).assets,
      );
    },
  });
}
const answered = (
  assets: readonly string[],
  status: (id: string) => string = () => "updated",
) => json({ results: assets.map((id) => ({ id, status: status(id) })) });

async function favouriteBoth(): Promise<void> {
  const tiles = await screen.findAllByRole("option");
  await fireEvent.click(screen.getByRole("button", { name: "Select" }));
  for (const one of tiles) await fireEvent.click(one);
  await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
}

describe("What an action did is shown once and spoken once", () => {
  it("library_favourite_shows_in_the_notice", async () => {
    const app = library((assets) => answered(assets));
    const status = recordStatus(pageStatus());

    await favouriteBoth();

    await waitFor(() => {
      expect(toasts(app)).toEqual(["Favourited 2 photos"]);
    });
    await settle();
    expect(status.stop()).not.toContain("Favourited 2 photos");
  });

  it("library_favourite_names_the_photos_that_were_gone", async () => {
    const app = library((assets) =>
      answered(assets, (id) => (id === asset(2) ? "not-found" : "updated")),
    );

    await favouriteBoth();

    await waitFor(() => {
      expect(toasts(app)).toEqual([
        "Favourited 1 photo; 1 is no longer available",
      ]);
    });
  });

  it("a_failed_library_write_keeps_the_choice_and_says_why_under_the_bar", async () => {
    const app = library(() => problem("Try later", 503));
    const status = recordStatus(pageStatus());

    await favouriteBoth();

    await waitFor(() => {
      expect(note()).toBe("Try later");
    });
    expect(
      screen.getByRole("toolbar", { name: "Selection" }).textContent,
    ).toContain("2 selected");
    expect(status.stop().filter((text) => text === "Try later")).toHaveLength(
      1,
    );
    expect(toasts(app)).toEqual([]);
  });

  it("a_removal_from_an_album_shows_in_the_notice", async () => {
    const s = albumServer([1, 2, 3]);
    await picked(1, 2);
    const status = recordStatus(pageStatus());

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(toasts(s.app)).toEqual([
        "Removed 2 photos from this album. They're still in your library.",
      ]);
    });
    await settle();
    expect(status.stop().join()).not.toContain("Removed");
  });

  it("a_failed_removal_keeps_the_choice_and_says_why_under_the_bar", async () => {
    const s = albumServer([1, 2], [() => problem("Try later", 503)]);
    await picked(1);

    await fireEvent.click(removeSelected());

    await waitFor(() => {
      expect(note()).toBe("Try later");
    });
    expect(tile(1).getAttribute("aria-selected")).toBe("true");
    expect(toasts(s.app)).toEqual([]);
  });

  it("a_failed_single_removal_from_the_menu_shows_in_the_notice", async () => {
    const s = albumServer([1, 2], [() => problem("Try later", 503)]);
    const list = await grid();

    list.focus();
    await fireEvent.keyDown(list, { key: "F10", shiftKey: true });
    await fireEvent.click(
      await within(document.body).findByRole("menuitem", {
        name: "Remove from album",
        hidden: true,
      }),
    );

    await waitFor(() => {
      expect(toasts(s.app)).toHaveLength(1);
    });
    expect(list).not.toBeNull();
  });

  it("a_library_write_that_fails_after_select_mode_was_left_shows_in_the_notice", async () => {
    const gate = held();
    const app = library(() => gate.promise as unknown as Response);
    const status = recordStatus(pageStatus());
    await favouriteBoth();
    await fireEvent.click(
      screen.getByRole("button", { name: "Leave selection" }),
    );

    gate.resolve(problem("Try later", 503));

    await waitFor(() => {
      expect(toasts(app)).toEqual(["Try later"]);
    });
    await settle();
    expect(status.stop()).not.toContain("Try later");
  });

  it("an_album_removal_that_fails_after_select_mode_was_left_shows_in_the_notice", async () => {
    const gate = held();
    const s = albumServer([1, 2], [() => gate.promise]);
    await picked(1);
    const status = recordStatus(pageStatus());
    await fireEvent.click(removeSelected());
    await fireEvent.click(select());

    gate.resolve(problem("Try later", 503));

    await waitFor(() => {
      expect(toasts(s.app)).toEqual(["Try later"]);
    });
    await settle();
    expect(status.stop()).not.toContain("Try later");
  });
});
