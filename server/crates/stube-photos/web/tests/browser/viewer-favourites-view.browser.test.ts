import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number, favourite: boolean) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-00000000000${String(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

/** A library whose favourites change as the member unfavourites, answering both views. */
function start(items: ReturnType<typeof tile>[], route: string) {
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" }, route });
  let version = 0;
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, location.origin);
    const shown = () =>
      url.searchParams.get("view") === "favourites"
        ? items.filter((item) => item.favourite)
        : items;
    if (url.pathname === "/api/photos/v1/assets/state") {
      const body = JSON.parse(typeof init?.body === "string" ? init.body : "{}") as {
        assets: string[];
        favourite: boolean;
      };
      for (const item of items) if (body.assets.includes(item.id)) item.favourite = body.favourite;
      version += 1;
      return Promise.resolve(
        json({ results: body.assets.map((id) => ({ id, status: "updated" })) }, '"s"'),
      );
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets") {
      const list = shown();
      return Promise.resolve(
        json(
          { buckets: list.length ? [{ key: "2026-07", count: list.length, etag: `"b${String(version)}"` }] : [] },
          `"l${String(version)}"`,
        ),
      );
    }
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: shown() }, `"c${String(version)}"`));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  return ctx;
}

const options = () => document.querySelectorAll('[role="option"]');

describe("Photos Favourites view in a real browser", () => {
  it("favourites_view_switch_by_keyboard", async () => {
    start([tile(1, true), tile(2, false), tile(3, true)], "/");
    await waitFor(() => {
      expect(options()).toHaveLength(3);
    });
    const all = screen.getByRole("radio", { name: "All photos" });
    let tabs = 0;
    while (document.activeElement !== all && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(all);

    await userEvent.keyboard("{ArrowRight}");

    await waitFor(() => {
      expect(screen.getByRole<HTMLInputElement>("radio", { name: "Favourites" }).checked).toBe(true);
      expect(options()).toHaveLength(2);
    });
  });

  it("unfavourite_last_item_by_keyboard_focuses_view_radio", async () => {
    start([tile(1, true), tile(2, false)], "/?view=favourites");
    await waitFor(() => {
      expect(options()).toHaveLength(1);
    });
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    listbox.focus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    await screen.findByRole("dialog");
    const button = screen.getByRole("button", { name: "Favourite" });
    expect(button.getAttribute("aria-pressed")).toBe("true");
    let tabs = 0;
    while (document.activeElement !== button && tabs < 10) {
      await userEvent.tab();
      tabs++;
    }
    expect(document.activeElement).toBe(button);

    await userEvent.keyboard(" ");

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    const checked = screen.getByRole("radio", { name: "Favourites" });
    await waitFor(() => {
      expect(document.activeElement).toBe(checked);
    });
    expect(screen.getByText("No favourites yet")).not.toBeNull();
  });
});
