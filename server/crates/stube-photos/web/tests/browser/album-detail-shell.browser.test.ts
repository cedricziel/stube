import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { back, focusedAfterBack } from "./album-head.ts";

const gid = (n: number) =>
  `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const summary = (n: number) => ({
  id: gid(n),
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});
const detail = (n: number) => ({
  id: gid(n),
  title: `Album ${String(n)}`,
  description: `About album ${String(n)}`,
  cover: null,
  sort: "taken_desc",
  revision: 1,
  role: "owner",
  updated_at: "2026-07-12T10:00:00Z",
});
const path = (n: number) => `/albums/${encodeURIComponent(gid(n))}`;

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
    ...init,
  });
const notFound = () =>
  new Response(
    JSON.stringify({
      type: "urn:stube:problem:not-found",
      title: "Not found",
      status: 404,
    }),
    {
      status: 404,
      headers: { "content-type": "application/problem+json" },
    },
  );

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/** Opens this route at this width; `gates` holds the album read of an album number until it settles. */
async function openAt(
  width: number,
  route: string,
  listed: readonly number[],
  gates: Record<number, Promise<void>> = {},
) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  const lists: string[] = [];
  const reads: string[] = [];
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    // The switch's number reads the shared list beside every visit; these tests are about the own one.
    // The sidebar's reads, in the largest pages, are not the ones counted here.
    if (url.searchParams.has("limit"))
      return Promise.resolve(new Response('{"items":[],"next_cursor":null}'));
    if (url.searchParams.get("filter") === "shared")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums") {
      lists.push(url.search);
      return Promise.resolve(
        json({ items: listed.map(summary), next_cursor: null }),
      );
    }
    if (url.pathname.endsWith("/assets"))
      return Promise.resolve(json({ items: [], next_cursor: null }));
    const read =
      /^\/api\/photos\/v1\/albums\/0{8}-0{4}-7000-8000-0*(\d+)$/.exec(
        url.pathname,
      );
    if (read) {
      const n = Number(read[1]);
      reads.push(url.pathname);
      const answer = () => (n >= 90 ? notFound() : json(detail(n)));
      const gate = gates[n];
      return gate ? gate.then(answer) : Promise.resolve(answer());
    }
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, lists, reads };
}

const tileOf = (n: number) =>
  document.querySelector<HTMLElement>(`[data-album-id="${gid(n)}"]`);
const presentTile = (n: number): HTMLElement => {
  const found = tileOf(n);
  if (!found) throw new Error(`no tile for album ${String(n)}`);
  return found;
};
const heading = () => document.querySelector<HTMLElement>("h1");

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("Album detail shell at %s width", (_, width) => {
  it("enter_and_space_open_an_album_and_focus_its_title", async () => {
    const { ctx } = await openAt(width, "/albums", [1, 2]);
    await waitFor(() => {
      expect(tileOf(2)).not.toBeNull();
    });

    tileOf(2)?.focus();
    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 2");
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(heading());
    });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(path(2));
    expect(document.body.textContent).toContain("About album 2");

    await userEvent.click(back(width));
    await waitFor(() => {
      expect(document.activeElement).toBe(focusedAfterBack(width, tileOf(2)));
    });
    tileOf(1)?.focus();
    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 1");
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(heading());
    });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(path(1));
  });

  it("back_focuses_the_tile_of_the_album_left", async () => {
    await openAt(width, "/albums", [1, 2]);
    await waitFor(() => {
      expect(tileOf(1)).not.toBeNull();
    });
    await userEvent.click(presentTile(1));
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 1");
    });

    await userEvent.click(back(width));

    await waitFor(() => {
      expect(document.activeElement).toBe(focusedAfterBack(width, tileOf(1)));
    });
  });

  it("history_back_focuses_the_tile_as_well", async () => {
    const { ctx } = await openAt(width, "/albums", [1, 2]);
    await waitFor(() => {
      expect(tileOf(2)).not.toBeNull();
    });
    await userEvent.click(presentTile(2));
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 2");
    });

    ctx.navigate("/albums");

    await waitFor(() => {
      expect(document.activeElement).toBe(tileOf(2));
    });
  });

  it("direct_entry_back_reads_the_list_and_focuses_the_tile", async () => {
    const { lists } = await openAt(width, path(2), [1, 2]);
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 2");
    });
    expect(lists).toHaveLength(0);

    await userEvent.click(back(width));

    await waitFor(() => {
      expect(document.activeElement).toBe(focusedAfterBack(width, tileOf(2)));
    });
    await waitFor(() => {
      expect(tileOf(2)).not.toBeNull();
    });
    expect(lists).toHaveLength(1);
  });

  it("back_to_a_list_without_the_album_focuses_the_heading", async () => {
    await openAt(width, path(3), [1, 2]);
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 3");
    });

    await userEvent.click(back(width));

    await waitFor(() => {
      expect(document.querySelector("[data-albums-heading]")).not.toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        focusedAfterBack(
          width,
          document.querySelector("[data-albums-heading]"),
        ),
      );
    });
    expect(tileOf(3)).toBeNull();
  });

  it("an_unavailable_album_takes_focus_and_offers_back", async () => {
    await openAt(width, path(99), [1, 2]);

    await waitFor(() => {
      expect(heading()?.textContent.trim()).toBe("This album isn't available");
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(heading());
    });

    await userEvent.click(back(width));

    await waitFor(() => {
      expect(document.querySelector("[data-albums-heading]")).not.toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        focusedAfterBack(
          width,
          document.querySelector("[data-albums-heading]"),
        ),
      );
    });
  });

  it("a_late_album_answer_does_not_move_focus", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const { ctx, reads } = await openAt(width, path(2), [1, 2], { 2: gate });
    await waitFor(() => {
      expect(reads).toHaveLength(1);
    });

    ctx.navigate("/albums");
    await waitFor(() => {
      expect(document.activeElement).toBe(tileOf(2));
    });
    tileOf(1)?.focus();
    release();
    await new Promise((resolve) => setTimeout(resolve, 60));

    expect(document.activeElement).toBe(tileOf(1));
    expect(document.body.textContent).not.toContain("About album 2");
  });

  it("an_answer_does_not_take_focus_from_where_the_member_went", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const { reads } = await openAt(width, path(2), [1, 2], { 2: gate });
    await waitFor(() => {
      expect(reads).toHaveLength(1);
    });
    // A sidebar, or on a phone, where an opened album has no tabs, something of the page around Photos.
    const nav =
      document.querySelector<HTMLElement>(
        'nav[aria-label="Photos sections"] button',
      ) ?? document.body.appendChild(document.createElement("button"));
    nav.focus();
    expect(document.activeElement).toBe(nav);

    release();
    await waitFor(() => {
      expect(heading()?.textContent).toBe("Album 2");
    });
    await new Promise((resolve) => setTimeout(resolve, 60));

    expect(document.activeElement).toBe(nav);
  });
});
