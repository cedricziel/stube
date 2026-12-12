import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const id = "00000000-0000-7000-8000-000000000001";
const tile = {
  id: `stube:photos:asset:${id}`,
  taken_local: "2026-07-12T10:00:01",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
};

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

describe("Photos Download original in a real browser", () => {
  it("download_original_by_keyboard", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
    ctx.api.mediaUrl = (path) => `/__missing__${path}`;
    ctx.api.fetch = (path) => {
      const { pathname } = new URL(path, location.origin);
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json({ buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] }, '"list"')
          : json({ items: [tile] }, '"c"'),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", { name: "Photo timeline" });
    await waitFor(() => {
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(1);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    const before = location.href;
    const link = screen.getByRole("link", { name: "Download original" });

    // The harness cannot observe a browser download, so this proves what the page controls:
    // no request before the click, a native download link, and a click that is not cancelled.
    expect(performance.getEntriesByType("resource").some((entry) => entry.name.includes("/original"))).toBe(false);
    expect(link.getAttribute("href")).toBe(`/__missing__/api/photos/v1/assets/${id}/original?v=v1`);
    expect(link.getAttribute("download")).toBe("");
    expect(link.hasAttribute("target")).toBe(false);
    let prevented: boolean | undefined;
    window.addEventListener("click", (event) => {
      prevented = event.defaultPrevented;
    });

    let tabs = 0;
    while (document.activeElement !== link && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(tabs).toBeGreaterThanOrEqual(1);
    expect(document.activeElement).toBe(link);
    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(prevented).toBe(false);
    });
    expect(location.href).toBe(before);
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(dialog.textContent).toContain("1 of 1 loaded");
  });
});
