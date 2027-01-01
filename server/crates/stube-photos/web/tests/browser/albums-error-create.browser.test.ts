import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const NEW_ID = "stube:photos:album:00000000-0000-7000-8000-000000000009";

const summary = (n: number, title = `Album ${String(n)}`) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});

const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
    ...init,
  });

const failure = () =>
  new Response(
    JSON.stringify({
      type: "urn:stube:problem:internal",
      title: "Albums are down",
      status: 500,
    }),
    {
      status: 500,
      headers: { "content-type": "application/problem+json" },
    },
  );

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/**
 * Opens the Albums screen at this width. The list answers `failures` times with a 500, then with
 * `after` (the new album is in it when the list is read again).
 */
async function openAlbums(
  width: number,
  failures: number,
  after: readonly unknown[],
  gate?: Promise<void>,
) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/albums",
  });
  const lists: string[] = [];
  const posts: unknown[] = [];
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    // The switch's number reads the shared list beside every visit; these tests are about the own one.
    // The sidebar's reads, in the largest pages, are not the ones counted here.
    if (url.searchParams.has("limit"))
      return Promise.resolve(new Response('{"items":[],"next_cursor":null}'));
    if (url.searchParams.get("filter") === "shared")
      return Promise.resolve(json({ items: [], next_cursor: null }));
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
      posts.push(JSON.parse(typeof init.body === "string" ? init.body : "{}"));
      return Promise.resolve(
        json(
          { ...summary(9, "Holiday"), sort: "taken_desc", revision: 1 },
          { status: 201 },
        ),
      );
    }
    if (url.pathname === "/api/photos/v1/albums") {
      lists.push(url.search);
      const answer = () =>
        lists.length <= failures
          ? failure()
          : json({ items: after, next_cursor: null });
      return lists.length === 2 && gate
        ? gate.then(answer)
        : Promise.resolve(answer());
    }
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { lists, posts };
}

const newAlbumButton = () =>
  page
    .getByRole("region", { name: "Albums" })
    .getByRole("button", { name: "New album", exact: true });

async function createHoliday(): Promise<void> {
  await userEvent.click(newAlbumButton());
  await userEvent.fill(page.getByLabelText("Title"), "Holiday");
  await userEvent.click(
    page.getByRole("button", { name: "Create album", exact: true }),
  );
}

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("New album from a list error at %s width", (_, width) => {
  it("new_album_is_offered_when_the_list_failed", async () => {
    await openAlbums(width, 1, []);

    await waitFor(() => {
      expect(document.body.textContent).toContain("Albums are down");
    });

    await expect.element(newAlbumButton()).toBeVisible();
    expect(document.body.textContent).toContain("Try again");
  });

  it("create_from_the_error_reloads_and_focuses_the_new_tile", async () => {
    const { lists, posts } = await openAlbums(width, 1, [
      summary(9, "Holiday"),
      summary(1),
    ]);
    await waitFor(() => {
      expect(document.body.textContent).toContain("Albums are down");
    });

    await createHoliday();

    await waitFor(() => {
      expect(
        document.querySelector(`[data-album-id="${NEW_ID}"]`),
      ).not.toBeNull();
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        document.querySelector(`[data-album-id="${NEW_ID}"]`),
      );
    });
    expect(lists).toHaveLength(2);
    expect(posts).toHaveLength(1);
    expect(document.body.textContent).toContain("Album created");
    expect(document.body.textContent).not.toContain("Albums are down");
  });

  it("the_dialog_closing_does_not_take_focus_while_the_list_is_read_again", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const { lists } = await openAlbums(
      width,
      1,
      [summary(9, "Holiday"), summary(1)],
      gate,
    );
    await waitFor(() => {
      expect(document.body.textContent).toContain("Albums are down");
    });

    await createHoliday();
    await waitFor(() => {
      expect(lists).toHaveLength(2);
    });
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(document.activeElement).not.toBe(
      document.querySelector("[data-albums-heading]"),
    );
    expect(document.body.textContent).not.toContain("Album created");

    release();

    await waitFor(() => {
      expect(document.activeElement).toBe(
        document.querySelector(`[data-album-id="${NEW_ID}"]`),
      );
    });
    expect(document.body.textContent).toContain("Album created");
  });

  it("create_from_the_error_with_a_failing_reload_keeps_the_problem_and_focuses_the_heading", async () => {
    const { lists, posts } = await openAlbums(width, 2, []);
    await waitFor(() => {
      expect(document.body.textContent).toContain("Albums are down");
    });

    await createHoliday();

    await waitFor(() => {
      expect(lists).toHaveLength(2);
    });
    await waitFor(() => {
      expect(document.activeElement).toBe(
        document.querySelector("[data-albums-heading]"),
      );
    });
    expect(document.body.textContent).toContain("Albums are down");
    expect(document.body.textContent).toContain("Album created");
    expect(posts).toHaveLength(1);
    await expect.element(newAlbumButton()).toBeVisible();
  });
});
