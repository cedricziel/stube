import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const assetId = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const items = [1, 2, 3, 4].map((n) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: null,
  thumb_v: "v1",
}));

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

describe("Photos viewer browser behavior", () => {
  it("viewer_keyboard_focus_returns_to_tile", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    ctx.api.mediaUrl = (path) => `/__missing__${path}`;
    ctx.api.fetch = (path) => {
      const { pathname } = new URL(path, location.origin);
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json(
              {
                buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }],
              },
              '"list"',
            )
          : json({ items }, '"c"'),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });
    const listbox = await screen.findByRole("listbox", {
      name: "Photo timeline",
    });
    await waitFor(() => {
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(4);
    });

    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("1 of 4 loaded");
    const close = screen
      .getByRole("button", { name: "Close" })
      .getBoundingClientRect();
    const stage = present(
      dialog.querySelector(".stage"),
    ).getBoundingClientRect();
    expect(close.bottom).toBeLessThanOrEqual(innerHeight);
    expect(stage.top).toBeGreaterThanOrEqual(close.bottom);
    const next = screen
      .getByRole("button", { name: "Next photo" })
      .getBoundingClientRect();
    expect(next.bottom).toBeLessThanOrEqual(innerHeight);
    expect(next.top).toBeGreaterThanOrEqual(stage.top);
    expect(next.bottom).toBeLessThanOrEqual(stage.bottom);
    await userEvent.keyboard("{ArrowRight}{ArrowRight}");
    expect(dialog.textContent).toContain("3 of 4 loaded");
    await userEvent.keyboard("{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
    const third = present(document.getElementById(`asset-${assetId(3)}`));
    expect(listbox.getAttribute("aria-activedescendant")).toBe(third.id);
    expect(getComputedStyle(third, "::after").boxShadow).not.toBe("none");

    await fireEvent.click(
      present(document.getElementById(`asset-${assetId(2)}`)),
    );
    await screen.findByRole("dialog");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).toBe(
      `asset-${assetId(2)}`,
    );
  });
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}
