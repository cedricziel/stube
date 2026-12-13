import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const album = (n: number) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: null,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag: '"x"' } });

/** Opens the timeline at this width, with two pages of albums behind the Albums tab. */
async function openAt(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets") return Promise.resolve(json({ buckets: [] }));
    if (url.pathname === "/api/photos/v1/albums")
      return Promise.resolve(
        url.searchParams.get("cursor") === "c2"
          ? json({ items: [album(3), album(4)], next_cursor: null })
          : json({ items: [album(1), album(2)], next_cursor: "c2" }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, element };
}

const navButton = (label: string) =>
  [...document.querySelectorAll<HTMLButtonElement>('nav[aria-label="Photos sections"] button')].find(
    (candidate) => candidate.textContent === label,
  );

describe("Albums at desktop width", () => {
  it("keyboard_reaches_nav_and_show_more", async () => {
    await openAt(1280);
    await waitFor(() => {
      expect(navButton("Albums")).toBeDefined();
    });
    navButton("Timeline")?.focus();

    await userEvent.keyboard("{Tab}");
    expect(document.activeElement).toBe(navButton("Albums"));
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 2");
    });
    expect(navButton("Albums")?.getAttribute("aria-current")).toBe("page");

    const more = [...document.querySelectorAll<HTMLButtonElement>("button")].find(
      (candidate) => candidate.textContent.trim() === "Show more albums",
    );
    more?.focus();
    expect(document.activeElement).toBe(more);
    await userEvent.keyboard("{Enter}");
    await waitFor(() => {
      expect(document.body.textContent).toContain("Album 4");
    });
    expect(document.body.textContent).toContain("Album 1");
  });
});
