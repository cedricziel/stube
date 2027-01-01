import { waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import { albumPath } from "../../src/albums.ts";
import {
  album,
  detailOf,
  json,
  open,
  type Options,
  pageOf,
  photo,
} from "../albums-helpers.ts";
import { recordedVideo } from "./recorded-video.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

// The shell shows an app in a shadow root. `document.activeElement` is then the element around it,
// whatever has the focus inside, and a listener on `window` gets that element as its target.

afterEach(() => page.viewport(414, 896));

const etag = { headers: { "content-type": "application/json", etag: '"x"' } };
const minute = (n: number, extra: Record<string, unknown> = {}) =>
  photo(n, {
    taken_local: `2026-07-12T10:${String(n).padStart(2, "0")}:00`,
    ...extra,
  });
const shows =
  (items: unknown[]): Options["timeline"] =>
  (url) =>
    url.pathname.endsWith("/buckets")
      ? json(
          {
            buckets: items.length
              ? [{ key: "2026-07", count: items.length, etag: '"b"' }]
              : [],
          },
          etag,
        )
      : json({ items }, etag);

function start(path: string, options: Options = {}) {
  const app = open(path, { ...options, appWindow: true });
  const root = app.element.getRootNode() as ShadowRoot;
  const inside = within(app.element);
  const focused = () => root.activeElement;
  const button = (name: string | RegExp) =>
    inside.findByRole("button", { name });
  return { ...app, root, inside, focused, button };
}

async function openFirst(
  items: unknown[],
  options: Options = {},
  video?: string,
) {
  const app = start("/", { ...options, timeline: shows(items) });
  if (video !== undefined)
    app.ctx.api.mediaUrl = (path) =>
      video.startsWith("data:") || path.includes("/original") ? video : path;
  const grid = await app.inside.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(app.root.querySelectorAll('[role="option"]')).toHaveLength(
      items.length,
    );
  });
  grid.focus();
  await userEvent.keyboard("{ArrowRight}{Enter}");
  const dialog = await app.inside.findByRole("dialog");
  await waitFor(() => {
    expect(dialog.textContent).toContain(`1 of ${String(items.length)} loaded`);
  });
  return { ...app, dialog };
}

const openVideo = async () =>
  openFirst(
    [minute(1, { kind: "video", duration_ms: 500 }), minute(2)],
    {},
    await recordedVideo(),
  );

/** Longer than anything that moves the focus after an answer takes. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 100));
const later = () => {
  let release = (): void => undefined;
  const gate = new Promise<void>((resolve) => (release = resolve));
  return {
    gate,
    release: () => {
      release();
    },
  };
};

describe("The photo viewer in an app window", () => {
  it("next_can_be_pressed_again_and_again", async () => {
    const { dialog, focused } = await openFirst([
      minute(1),
      minute(2),
      minute(3),
      minute(4),
    ]);
    const next = within(dialog).getByRole("button", { name: /^Next/ });
    next.focus();

    await userEvent.keyboard("{Enter}");
    await settle();
    expect(focused()).toBe(next);
    await userEvent.keyboard("{Enter}");

    expect(dialog.textContent).toContain("3 of 4 loaded");
  });

  it("arrow_keys_go_on_from_a_video_that_just_opened", async () => {
    const { dialog, focused } = await openVideo();
    await settle();
    expect(focused()).toBe(dialog);

    await userEvent.keyboard("{ArrowRight}");

    expect(dialog.textContent).toContain("2 of 2 loaded");
  });

  it("arrow_keys_on_the_player_stay_with_the_player", async () => {
    const { dialog, focused } = await openVideo();
    await settle();
    const player = dialog.querySelector("video");
    player?.focus();
    expect(focused()).toBe(player);

    await userEvent.keyboard("{ArrowRight}");

    expect(dialog.textContent).toContain("1 of 2 loaded");
  });
});

describe("A zoomed photo in an app window", () => {
  it("arrow_keys_move_the_photo_and_not_the_viewer", async () => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [4000, 3000];
    canvas.getContext("2d")?.fillRect(0, 0, 4000, 3000);
    const { dialog, root } = await openFirst(
      [minute(1, { w: 4000, h: 3000 }), minute(2, { w: 4000, h: 3000 })],
      {},
      canvas.toDataURL(),
    );
    (await within(dialog).findByRole("button", { name: "Zoom" })).click();
    const zoomed = await waitFor(() => {
      const found = root.querySelector<HTMLElement>(".canvas.actual");
      if (!found) throw new Error("not zoomed");
      return found;
    });
    zoomed.focus();

    await userEvent.keyboard("{ArrowRight}");

    expect(dialog.textContent).toContain("1 of 2 loaded");
  });
});

describe("Show more in an app window", () => {
  const twoPages = (url: URL) =>
    url.searchParams.has("cursor")
      ? pageOf([album(3)])
      : pageOf([album(1), album(2)], "c1");

  it("the_last_albums_hand_the_focus_to_the_heading", async () => {
    const { root, button, focused } = start("/albums", { albums: twoPages });
    (await button("Show more albums")).focus();

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(root.querySelectorAll("[data-album-id]")).toHaveLength(3);
    });
    await settle();
    expect(focused()).toBe(root.querySelector("[data-albums-heading]"));
  });

  it("photos_loaded_after_a_retry_hand_the_focus_to_the_first_new_one", async () => {
    let reads = 0;
    const { root, button, focused } = start(albumPath(album(1).id), {
      detail: () => json(detailOf(1)),
      assets: (url) =>
        !url.searchParams.has("cursor")
          ? pageOf([minute(1), minute(2)], "c1")
          : (reads += 1) === 1
            ? new Response("{}", { status: 500 })
            : pageOf([minute(3)]),
    });
    (await button("Try again")).focus();

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(root.querySelectorAll('[role="option"]')).toHaveLength(3);
    });
    await settle();
    const list = root.querySelector('[role="listbox"]');
    expect(focused()).toBe(list);
    expect(list?.getAttribute("aria-activedescendant")).toBe(
      root.querySelectorAll('[role="option"]')[2]?.id,
    );
  });

  it("photos_that_start_over_hand_the_focus_to_the_title", async () => {
    const refused = () =>
      new Response(
        JSON.stringify({
          type: "about:blank",
          title: "Bad cursor",
          status: 400,
          errors: [{ pointer: "/cursor", detail: "" }],
        }),
        {
          status: 400,
          headers: { "content-type": "application/problem+json" },
        },
      );
    let reads = 0;
    const { root, button, focused, photoRequests } = start(
      albumPath(album(1).id),
      {
        detail: () => json(detailOf(1)),
        assets: () => {
          reads += 1;
          if (reads === 2) return new Response("{}", { status: 500 });
          if (reads === 3) return refused();
          return pageOf([minute(1), minute(2)], reads === 1 ? "c1" : null);
        },
      },
    );
    (await button("Try again")).focus();

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(photoRequests()).toHaveLength(4);
    });
    await settle();
    expect(focused()).toBe(root.querySelector("h1"));
  });

  it("the_last_albums_to_pick_from_hand_the_focus_to_the_first_new_one", async () => {
    const { dialog, inside, focused } = await openFirst([minute(1)], {
      albums: twoPages,
      sidebar: twoPages,
    });
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Add to album" }),
    );
    const more = await inside.findByRole("button", {
      name: "Show more albums",
    });
    more.focus();

    await userEvent.keyboard("{Enter}");

    const third = await inside.findByRole("radio", { name: /Album 3/ });
    await settle();
    expect(focused()).toBe(third);
  });
});

describe("Moving between sections in an app window", () => {
  const nav = "nav[aria-label='Photos sections']";

  it("a_tab_that_is_pressed_keeps_the_focus_on_a_narrow_window", async () => {
    await page.viewport(414, 896);
    const { root, focused } = start("/", {
      timeline: shows([minute(1)]),
      albums: () => pageOf([album(1)]),
    });
    const tab = () =>
      root.querySelector<HTMLElement>(`${nav} [data-section='albums']`);
    // The first measure of the window may still swap the sidebar for the tabs.
    await settle();
    tab()?.focus();
    expect(focused()).toBe(tab());

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(root.querySelector("[data-album-id]")).not.toBeNull();
    });
    await settle();
    expect(focused()).toBe(tab());
  });

  it.each([
    ["section", `${nav} [data-section='albums']`],
    ["month_slider", "input[type=range]"],
  ])("the_%s_keeps_the_focus_when_the_window_gets_narrow", async (_, what) => {
    await page.viewport(1280, 844);
    const { element, focused } = start("/", {
      timeline: shows([minute(1), minute(2)]),
    });
    const control = await waitFor(() => {
      const found = element.querySelector<HTMLElement>(what);
      if (!found) throw new Error(`no ${what}`);
      return found;
    });
    await settle();
    control.focus();
    expect(focused()).toBe(control);

    await page.viewport(414, 844);

    await waitFor(() => {
      expect(control.isConnected).toBe(false);
    });
    await settle();
    expect(focused()).toBe(element.querySelector(what));
  });
});

describe("Answers that come late in an app window", () => {
  it("a_photo_that_leaves_the_view_takes_no_focus_from_where_somebody_went", async () => {
    await page.viewport(1280, 844);
    const { gate, release } = later();
    let items = [minute(1), minute(2), minute(3)];
    const { root, inside, button, focused, ctx } = start("/", {
      timeline: (url) => shows(items)?.(url),
      other: (url, init) => {
        if (
          !init?.method ||
          init.method === "GET" ||
          url.pathname.includes("/albums")
        )
          return undefined;
        return gate.then(() => {
          items = items.slice(1);
          return json({ results: [{ status: "updated" }] });
        });
      },
    });
    const grid = await inside.findByRole("listbox", { name: "Photo timeline" });
    await waitFor(() => {
      expect(root.querySelectorAll('[role="option"]')).toHaveLength(3);
    });
    await userEvent.click(await button("Select"));
    grid.focus();
    await userEvent.keyboard("{ArrowRight} ");
    await userEvent.click(
      within(await inside.findByRole("toolbar")).getByRole("button", {
        name: "Archive",
      }),
    );
    const elsewhere = root.querySelector<HTMLElement>(
      "nav[aria-label='Photos sections'] button",
    );
    elsewhere?.focus();
    expect(focused()).toBe(elsewhere);

    release();

    await waitFor(() => {
      expect(root.querySelectorAll('[role="option"]')).toHaveLength(2);
    });
    expect(ctx.calls.toast).toHaveLength(1);
    await settle();
    expect(focused()).toBe(elsewhere);
  });

  it("an_album_that_is_read_again_puts_the_focus_on_its_title", async () => {
    const { root, inside, button, focused } = start(albumPath(album(1).id), {
      detail: (_, count) =>
        count === 1 ? new Response("{}", { status: 500 }) : json(detailOf(1)),
      assets: () => pageOf([minute(1)]),
    });
    await button("Try again");
    await settle();
    (await button("Try again")).focus();

    await userEvent.keyboard("{Enter}");

    await inside.findByRole("heading", { name: "Album 1" });
    await settle();
    expect(focused()).toBe(root.querySelector("h1"));
  });

  it.each([
    [
      "the_album_somebody_came_from",
      albumPath(album(2).id),
      `[data-album-id="${album(2).id}"]`,
    ],
    [
      "the_heading_of_a_list_opened_directly",
      "/albums",
      "[data-albums-heading]",
    ],
  ])(
    "a_list_that_loads_on_the_second_try_puts_the_focus_on_%s",
    async (_, path, target) => {
      const { root, button, focused, ctx } = start(path, {
        detail: () => json(detailOf(2)),
        albums: (_url, count) =>
          count === 1
            ? new Response("{}", { status: 500 })
            : pageOf([album(1), album(2)]),
      });
      if (path !== "/albums") {
        await waitFor(() => {
          expect(root.querySelector("h1")?.textContent).toBe("Album 2");
        });
        ctx.navigate("/albums");
      }
      await button("Try again");
      await settle();
      (await button("Try again")).focus();

      await userEvent.keyboard("{Enter}");

      await waitFor(() => {
        expect(root.querySelectorAll("[data-album-id]")).toHaveLength(2);
      });
      await settle();
      expect(focused()).toBe(root.querySelector(target));
    },
  );
});
