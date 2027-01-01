import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number, month: string) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-00000000000${String(n)}`,
  taken_local: `${month}-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
});

const library: Record<string, ReturnType<typeof tile>[]> = {
  "2026-07": [tile(1, "2026-07")],
  "2026-06": [tile(2, "2026-06"), tile(3, "2026-06")],
  "2026-05": [tile(4, "2026-05")],
};

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

describe("Photos timeline with a failed month in a real browser", () => {
  it("grid_arrows_skip_items_of_failed_month", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    let down = false;
    ctx.api.fetch = (path) => {
      const { pathname } = new URL(path, location.origin);
      if (pathname === "/api/photos/v1/timeline/buckets")
        return Promise.resolve(
          json(
            {
              buckets: Object.entries(library).map(([key, items]) => ({
                key,
                count: items.length,
                etag: `"${key}${down ? "-newer" : ""}"`,
              })),
            },
            down ? '"list-newer"' : '"list"',
          ),
        );
      const key = /\/buckets\/(\d{4}-\d{2})$/.exec(pathname)?.[1] ?? "";
      if (key === "2026-06" && down)
        return Promise.resolve(
          new Response(
            JSON.stringify({
              type: "about:blank",
              title: "Unavailable",
              status: 503,
            }),
            {
              status: 503,
              headers: { "content-type": "application/problem+json" },
            },
          ),
        );
      return Promise.resolve(json({ items: library[key] ?? [] }, `"c${key}"`));
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await userEvent.fill(
      screen.getByRole("slider", { name: "Jump to month" }),
      "1",
    );
    await waitFor(() => {
      for (const key of Object.keys(library))
        expect(
          document
            .querySelector(`[data-month-key="${key}"]`)
            ?.getAttribute("data-loaded"),
        ).toBe("true");
    });
    // June has a newer version whose read fails when the window comes back into focus; it keeps its two assets.
    down = true;
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => {
      expect(
        document.querySelector('[data-month-key="2026-06"]')?.textContent,
      ).toContain("Unavailable");
    });
    listbox.focus();

    const hidden = [
      library["2026-06"]?.[0]?.id,
      library["2026-06"]?.[1]?.id,
    ].map((id) => `asset-${(id ?? "").slice("stube:photos:asset:".length)}`);
    const focused = () => listbox.getAttribute("aria-activedescendant");
    const named = (n: number) =>
      `asset-00000000-0000-7000-8000-00000000000${String(n)}`;
    await userEvent.keyboard("{Home}");
    await userEvent.keyboard("{ArrowRight}");
    expect(hidden).not.toContain(focused());
    const start = focused();
    await userEvent.keyboard("{ArrowRight}");
    expect(focused()).toBe(named(4));
    await userEvent.keyboard("{ArrowLeft}");
    expect(focused()).toBe(start);
    expect(hidden).not.toContain(focused());
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    // The fourth of the four assets (June's two are listed in the viewer though June shows an error),
    // whichever way its preview request ends: a failed image is replaced, so the image is no witness.
    await waitFor(() => {
      expect(dialog.textContent).toContain("4 of 4 loaded");
    });
  });
});
