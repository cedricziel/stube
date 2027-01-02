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
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/**
 * Opens this route at this width. The list's first page holds albums 1 and 2 and leads to a second
 * page with album 5; `gate` holds the list's first answer until it settles.
 */
async function openAt(width: number, route: string, gate?: Promise<void>) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums") {
      const second = url.searchParams.get("cursor") === "c1";
      const answer = () =>
        json({
          items: second ? [summary(5)] : [summary(1), summary(2)],
          next_cursor: second ? null : "c1",
        });
      return gate && !second ? gate.then(answer) : Promise.resolve(answer());
    }
    const read = /\/albums\/0{8}-0{4}-7000-8000-0*(\d+)$/.exec(url.pathname);
    if (read)
      return Promise.resolve(
        json({
          id: gid(Number(read[1])),
          title: `Album ${read[1] ?? ""}`,
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return ctx;
}

const path = (n: number) => `/albums/${encodeURIComponent(gid(n))}`;
const tileOf = (n: number) =>
  document.querySelector<HTMLElement>(`[data-album-id="${gid(n)}"]`);
const heading = () =>
  document.querySelector<HTMLElement>("[data-albums-heading]");
const status = () =>
  [...document.querySelectorAll('[role="status"]')].find(
    (node) => node.closest("dialog") === null,
  )?.textContent;

describe.each([
  ["desktop", 1280],
  ["phone", 414],
])("Album focus guards at %s width", (_, width) => {
  it("delayed_back_to_list_does_not_steal_navigation_focus", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    await openAt(width, path(2), gate);
    await waitFor(() => {
      expect(document.querySelector("h1")?.textContent).toBe("Album 2");
    });
    await userEvent.click(back(width));
    // A sidebar, or on a phone, where an opened album has no tabs, something of the page around Photos.
    const nav =
      document.querySelector<HTMLElement>(
        'nav[aria-label="Photos sections"] button',
      ) ?? document.body.appendChild(document.createElement("button"));
    nav.focus();
    expect(document.activeElement).toBe(nav);

    release();
    await waitFor(() => {
      expect(tileOf(2)).not.toBeNull();
    });
    await new Promise((resolve) => setTimeout(resolve, 60));

    expect(document.activeElement).toBe(nav);
    expect(status() ?? "").toBe("");
  });

  it("back_from_album_on_page_two_focuses_heading_or_tile", async () => {
    const ctx = await openAt(width, path(5));
    await waitFor(() => {
      expect(document.querySelector("h1")?.textContent).toBe("Album 5");
    });

    await userEvent.click(back(width));

    await waitFor(() => {
      expect(document.activeElement).toBe(focusedAfterBack(width, heading()));
    });
    expect(tileOf(5)).toBeNull();

    const more = [
      ...document.querySelectorAll<HTMLButtonElement>("button"),
    ].find((b) => b.textContent.trim() === "Show more albums");
    more?.focus();
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(tileOf(5)).not.toBeNull();
    });
    const tile = tileOf(5);
    if (!tile) throw new Error("no tile for album 5");
    await userEvent.click(tile);
    await waitFor(() => {
      expect(document.querySelector("h1")?.textContent).toBe("Album 5");
    });
    ctx.navigate("/albums");

    await waitFor(() => {
      expect(document.activeElement).toBe(tileOf(5));
    });
  });
});
