import { albumPath } from "../src/albums.ts";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import {
  album,
  detailOf,
  json,
  open,
  pageOf,
  photo,
} from "./albums-helpers.ts";

const SHARED = (n: number, extra: Record<string, unknown> = {}) =>
  album(n, {
    role: "viewer",
    owner: "stube:core:account:a1",
    shared: true,
    ...extra,
  });
const READ_AT = "2026-07-12T10:00:00.123456Z";

interface Sent {
  readonly path: string;
  readonly key: string | null;
  readonly body: unknown;
}

/** Both lists, album details, and the `seen` calls the screens send; `after` is served once one landed. */
function server(
  lists: {
    own?: unknown[];
    shared?: unknown[];
    after?: { own?: unknown[]; shared?: unknown[] };
  },
  options: {
    path?: string;
    detail?: Record<string, unknown>;
    assets?: unknown[];
    fail?: boolean;
  } = {},
) {
  const sent: Sent[] = [];
  const app = open(options.path ?? "/albums", {
    albums: (url) => {
      const which =
        url.searchParams.get("filter") === "shared" ? "shared" : "own";
      const served = sent.length > 0 && lists.after ? lists.after : lists;
      return pageOf(served[which] ?? []);
    },
    detail: () =>
      json(
        detailOf(2, { role: "viewer", read_at: READ_AT, ...options.detail }),
      ),
    assets: () =>
      options.fail
        ? new Response(null, { status: 500 })
        : json({ items: options.assets ?? [photo(1)], next_cursor: null }),
    other: (url, init) => {
      if (!url.pathname.endsWith("/seen")) return undefined;
      sent.push({
        path: url.pathname,
        key: new Headers(init?.headers).get("idempotency-key"),
        body: JSON.parse(typeof init?.body === "string" ? init.body : "null"),
      });
      return new Response(null, { status: 204 });
    },
  });
  return { ...app, sent };
}

const switchButton = (name: RegExp) =>
  within(screen.getByRole("group", { name: "Albums to show" })).getByRole(
    "button",
    { name },
  );
const tile = (n: number) =>
  screen.findByRole("button", { name: new RegExp(`Album ${String(n)}`) });
const marker = (element: HTMLElement) =>
  element.querySelector("[data-new]")?.textContent ?? null;

describe("new markers in the album lists", () => {
  it("an_album_never_opened_says_new_and_one_with_more_says_how_many", async () => {
    server({
      own: [album(1, { new_count: 3 })],
      shared: [
        SHARED(2, { never_opened: true }),
        SHARED(3, { never_opened: false, new_count: 100 }),
        SHARED(4, { never_opened: false, new_count: 0 }),
        SHARED(5),
      ],
    });
    expect(marker(await tile(1))).toBe("3 new");

    await fireEvent.click(switchButton(/Shared with me/));

    expect(marker(await tile(2))).toBe("New");
    expect(marker(await tile(3))).toBe("99+ new");
    expect(marker(await tile(4))).toBeNull();
    expect(marker(await tile(5))).toBeNull();
  });

  it("the_switch_counts_the_shared_albums_with_something_new_on_every_page", async () => {
    open("/albums", {
      albums: (url) => {
        if (url.searchParams.get("filter") !== "shared")
          return pageOf([album(1)]);
        return url.searchParams.get("cursor") === null
          ? pageOf([SHARED(2, { never_opened: true }), SHARED(3)], "c2")
          : pageOf([SHARED(4, { new_count: 1 })]);
      },
    });
    await tile(1);

    await waitFor(() => {
      expect(switchButton(/Shared with me/).textContent).toMatch(
        /Shared with me\s*2\s*new/,
      );
    });
  });

  it("the_switch_says_nothing_when_nothing_is_new", async () => {
    const app = server({
      own: [album(1)],
      shared: [SHARED(2, { new_count: 0 })],
    });
    await tile(1);
    await waitFor(() => {
      expect(app.requests.some((r) => r.includes("filter=shared"))).toBe(true);
    });

    expect(switchButton(/Shared with me/).textContent.trim()).toBe(
      "Shared with me",
    );
  });
});

describe("the switch and the tiles", () => {
  const marked = () =>
    [...document.querySelectorAll("[data-album-id] [data-new]")].length;

  it("agree_when_something_new_arrives_before_the_shared_list_is_opened", async () => {
    let arrived = false;
    open("/albums", {
      albums: (url) =>
        url.searchParams.get("filter") === "shared"
          ? pageOf([
              SHARED(2, { never_opened: true }),
              SHARED(3, { new_count: arrived ? 3 : 0 }),
            ])
          : pageOf([album(1)]),
    });
    await tile(1);
    await waitFor(() => {
      expect(switchButton(/Shared with me/).textContent).toMatch(/1\s*new/);
    });
    arrived = true;

    await fireEvent.click(switchButton(/Shared with me/));

    await waitFor(() => {
      expect(marked()).toBe(2);
      expect(switchButton(/Shared with me/).textContent).toMatch(/2\s*new/);
    });
  });

  it("come_from_the_same_read_when_the_shared_list_is_on_screen_first", async () => {
    let reads = 0;
    open("/albums", {
      albums: (url) => {
        if (url.searchParams.get("filter") !== "shared") return pageOf([]);
        reads += 1;
        return pageOf([SHARED(2, { never_opened: true })]);
      },
    });

    await waitFor(() => {
      expect(marked()).toBe(1);
    });

    expect(reads).toBe(1);
  });
});

describe("seeing an album", () => {
  it("is_reported_once_its_photos_are_shown_with_when_the_album_was_read", async () => {
    const app = server(
      { shared: [SHARED(2)] },
      { path: albumPath(album(2).id) },
    );

    await waitFor(() => {
      expect(app.sent).toHaveLength(1);
    });

    expect(app.sent[0]?.path).toBe(
      "/api/photos/v1/albums/00000000-0000-7000-8000-000000000002/seen",
    );
    expect(app.sent[0]?.body).toEqual({ through: READ_AT });
    expect(app.sent[0]?.key).toMatch(/^"[0-9a-f-]{36}"$/);
  });

  it("an_album_with_no_photos_is_seen_too", async () => {
    const app = server({}, { path: albumPath(album(2).id), assets: [] });

    await waitFor(() => {
      expect(app.sent).toHaveLength(1);
    });
  });

  it("photos_that_could_not_be_loaded_are_not_seen", async () => {
    const app = server({}, { path: albumPath(album(2).id), fail: true });

    await screen.findByRole("button", { name: /try again/i });

    expect(app.sent).toEqual([]);
  });

  it("leaves_no_marker_on_the_list_the_member_comes_back_to", async () => {
    const app = server({
      own: [album(2, { new_count: 4 })],
      after: { own: [album(2, { new_count: 0 })] },
    });
    expect(marker(await tile(2))).toBe("4 new");

    app.ctx.navigate(albumPath(album(2).id));
    await waitFor(() => {
      expect(app.sent).toHaveLength(1);
    });
    app.ctx.navigate("/albums");

    await waitFor(async () => {
      expect(marker(await tile(2))).toBeNull();
    });
  });
});

describe("new markers elsewhere", () => {
  /** What the reads that ask for every album at once answer: the sidebar, the bar and the switch. */
  const everything =
    (own: unknown[], shared: unknown[] = []) =>
    (url: URL) =>
      pageOf(url.searchParams.get("filter") === "shared" ? shared : own);
  const sidebar = () =>
    screen.getByRole("navigation", { name: "Photos sections" });

  it("the_sidebar_says_how_many_are_new_on_your_own_album_and_keeps_the_order", async () => {
    open("/albums", {
      sidebar: everything([
        album(1, { count: 5 }),
        album(2, { count: 9, new_count: 3 }),
      ]),
    });

    const marked = await within(sidebar()).findByRole("button", {
      name: /Album 2\s*3 new/,
    });

    expect(
      within(sidebar()).getByRole("button", { name: /Album 1\s*5/ }),
    ).toBeTruthy();
    expect(marked.textContent).not.toContain("9");
    const rows = [...sidebar().querySelectorAll("[data-album-row]")].map(
      (row) => row.textContent,
    );
    expect(rows.map((text) => /Album \d/.exec(text)?.[0])).toEqual([
      "Album 1",
      "Album 2",
    ]);
  });

  it("the_my_albums_switch_counts_your_albums_with_something_new_beyond_the_loaded_page", async () => {
    open("/albums", {
      albums: (url) =>
        url.searchParams.has("cursor")
          ? pageOf([])
          : pageOf([album(1, { new_count: 4 })], "more"),
      sidebar: everything([
        album(1, { new_count: 4 }),
        album(9, { new_count: 1 }),
        album(8),
      ]),
    });
    await tile(1);

    await waitFor(() => {
      expect(switchButton(/My albums/).textContent).toMatch(
        /My albums\s*2\s*new/,
      );
    });
  });

  it("seeing_your_album_takes_it_out_of_the_switch_count", async () => {
    const app = server({
      own: [album(2, { new_count: 4 })],
      after: { own: [album(2, { new_count: 0 })] },
    });
    await waitFor(() => {
      expect(switchButton(/My albums/).textContent).toMatch(/1\s*new/);
    });

    app.ctx.navigate(albumPath(album(2).id));
    await waitFor(() => {
      expect(app.sent).toHaveLength(1);
    });
    app.ctx.navigate("/albums");

    await waitFor(() => {
      expect(switchButton(/My albums/).textContent.trim()).toBe("My albums");
    });
  });

  describe("on a phone", () => {
    beforeEach(() => {
      Object.defineProperty(HTMLElement.prototype, "clientWidth", {
        configurable: true,
        get: () => 390,
      });
    });
    afterEach(() => {
      Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
    });

    it("the_albums_entry_says_how_many_albums_have_something_new", async () => {
      open("/", {
        sidebar: everything(
          [album(1, { new_count: 4 }), album(2)],
          [SHARED(3, { never_opened: true }), SHARED(4)],
        ),
      });

      expect(
        await screen.findByRole("button", { name: /^Albums\s*2\s*new$/ }),
      ).toBeTruthy();
    });

    it("the_albums_entry_says_only_its_name_when_nothing_is_new", async () => {
      const app = open("/", { sidebar: everything([album(1)], [SHARED(2)]) });

      await waitFor(() => {
        expect(app.requests.some((r) => r.includes("filter=shared"))).toBe(
          true,
        );
      });

      // The bar replaces the sidebar once the window is measured.
      await waitFor(() => {
        expect(
          document.querySelector("[data-section='albums']"),
        ).not.toBeNull();
      });

      expect(screen.getByRole("button", { name: "Albums" })).toBeTruthy();
    });
  });
});
