import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { viewerStatusText } from "../status.ts";

const id = "00000000-0000-7000-8000-000000000001";
const global = `stube:photos:asset:${id}`;
const tile = {
  id: global,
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
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

describe("Photos Favourite in a real browser", () => {
  it("favourite_by_keyboard", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    let favourite = false;
    let release: (() => void) | undefined;
    const writes: {
      path: string;
      method: string | undefined;
      body: unknown;
    }[] = [];
    ctx.api.fetch = (path, init) => {
      const { pathname } = new URL(path, location.origin);
      if (pathname === "/api/photos/v1/assets/state") {
        writes.push({
          path: pathname,
          method: init?.method,
          body: JSON.parse(typeof init?.body === "string" ? init.body : "null"),
        });
        return new Promise<Response>((resolve) => {
          release = () => {
            favourite = true;
            resolve(
              json({ results: [{ id: global, status: "updated" }] }, '"s"'),
            );
          };
        });
      }
      return Promise.resolve(
        pathname === "/api/photos/v1/timeline/buckets"
          ? json(
              {
                buckets: [
                  {
                    key: "2026-07",
                    count: 1,
                    etag: favourite ? '"b2"' : '"b"',
                  },
                ],
              },
              favourite ? '"l2"' : '"l"',
            )
          : json(
              { items: [{ ...tile, favourite }] },
              favourite ? '"c2"' : '"c"',
            ),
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
      expect(listbox.querySelectorAll('[role="option"]')).toHaveLength(1);
    });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    const dialog = await screen.findByRole("dialog");
    const button = screen.getByRole("button", { name: "Favourite" });
    expect(button.getAttribute("aria-pressed")).toBe("false");
    expect(writes).toEqual([]);

    let tabs = 0;
    while (document.activeElement !== button && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(tabs).toBeGreaterThanOrEqual(1);
    expect(document.activeElement).toBe(button);
    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(writes).toHaveLength(1);
    });
    // Nothing flips before the server answers.
    expect(button.getAttribute("aria-pressed")).toBe("false");
    release?.();
    await waitFor(() => {
      expect(button.getAttribute("aria-pressed")).toBe("true");
    });
    expect(writes).toEqual([
      {
        path: "/api/photos/v1/assets/state",
        method: "POST",
        body: { assets: [global], favourite: true },
      },
    ]);
    expect(document.activeElement).toBe(button);
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(viewerStatusText()).toBe("");
  });
});
