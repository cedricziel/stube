import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import type { CollectionEvent } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../src/index.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";

const assetId = (n: number) => `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;

const asset = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: "AQID",
  thumb_v: "v1",
  ...extra,
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

const mounted: (() => void)[] = [];

beforeAll(() => {
  polyfillDialog();
});

afterEach(() => {
  Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected the element to exist");
  return value;
}

function open(initial: readonly Record<string, unknown>[]) {
  let items = initial;
  const listeners: ((event: CollectionEvent) => void)[] = [];
  for (const name of ["clientWidth", "clientHeight"] as const) {
    Object.defineProperty(HTMLElement.prototype, name, {
      configurable: true,
      get: () => (name === "clientWidth" ? 960 : 600),
    });
  }
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.events.subscribe = (_collections, listener) => {
    listeners.push(listener);
    return () => undefined;
  };
  ctx.api.fetch = (path) => {
    const { pathname } = new URL(path, "http://stube.test");
    if (pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count: items.length, etag: '"b"' }] }, '"list"'),
      );
    if (pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items }, '"c"'));
    return Promise.resolve(new Response(null, { status: 404 }));
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  return {
    replaceItems(next: readonly Record<string, unknown>[]) {
      items = next;
      listeners[0]?.({ kind: "changed", changed: { "photos/asset": { changed: "updated" } } });
    },
  };
}

async function tiles() {
  const listbox = await screen.findByRole("listbox", { name: "Photo timeline" });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]').length).toBeGreaterThan(0);
  });
  return { listbox, options: [...listbox.querySelectorAll<HTMLElement>('[role="option"]')] };
}

const three = () => [asset(1), asset(2), asset(3)];

describe("Photos preview viewer", () => {
  it("click_opens_preview_of_tile", async () => {
    open(three());
    const { options } = await tiles();

    await fireEvent.click(present(options[1]));

    const dialog = await screen.findByRole("dialog");
    const image = present(dialog.querySelector<HTMLImageElement>("img.preview"));
    expect(image.getAttribute("src")).toContain(`/assets/${assetId(2)}/thumbnail/preview?v=v1`);
    expect(dialog.textContent).toContain("2 of 3 loaded");
    expect(dialog.textContent).toContain("photo from 2026-07-12T10:00:02");
  });

  it("enter_opens_active_tile", async () => {
    open(three());
    const { listbox } = await tiles();
    listbox.focus();

    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    expect(listbox.getAttribute("aria-activedescendant")).toBe(`asset-${assetId(1)}`);
    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    await fireEvent.keyDown(listbox, { key: "Enter" });

    const dialog = await screen.findByRole("dialog");
    expect(
      present(dialog.querySelector("img.preview")).getAttribute("src"),
    ).toContain(`/assets/${assetId(2)}/thumbnail/preview`);
  });

  it("preview_arrows_and_escape_restore_focus", async () => {
    open(three());
    const { listbox } = await tiles();
    listbox.focus();
    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    await fireEvent.keyDown(listbox, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    expect(screen.getByRole("button", { name: "Previous photo" }).getAttribute("aria-disabled")).toBe("true");

    await fireEvent.keyDown(dialog, { key: "ArrowRight" });
    await fireEvent.keyDown(dialog, { key: "ArrowRight" });
    expect(dialog.textContent).toContain("3 of 3 loaded");
    expect(screen.getByRole("button", { name: "Next photo" }).getAttribute("aria-disabled")).toBe("true");
    await fireEvent.keyDown(dialog, { key: "Escape" });

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).toBe(`asset-${assetId(3)}`);
    expect(document.getElementById(`asset-${assetId(3)}`)?.getAttribute("role")).toBe("option");
  });

  it("unavailable_preview_shows_message", async () => {
    open(three());
    const { options } = await tiles();
    await fireEvent.click(present(options[0]));
    const dialog = await screen.findByRole("dialog");

    await fireEvent.error(present(dialog.querySelector("img.preview")));

    await waitFor(() => {
      expect(dialog.textContent).toContain("Preview unavailable");
    });
    expect(dialog.querySelector("img.preview")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    expect(dialog.textContent).toContain("2 of 3 loaded");
    expect(dialog.textContent).not.toContain("Preview unavailable");
    expect(dialog.querySelector("img.preview")).not.toBeNull();
  });

  it("video_shows_poster_without_playback", async () => {
    open([asset(1, { kind: "video", duration_ms: 62_000 })]);
    const { options } = await tiles();

    await fireEvent.click(present(options[0]));

    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("Video");
    expect(dialog.textContent).toContain("1:02");
    expect(
      present(dialog.querySelector("img.preview")).getAttribute("src"),
    ).toContain("/thumbnail/preview");
    expect(dialog.querySelector("video, audio, source")).toBeNull();
  });

  it("end_button_keeps_focus_at_last_photo", async () => {
    open(three());
    const { options } = await tiles();
    await fireEvent.click(present(options[1]));
    const next = screen.getByRole("button", { name: "Next photo" });
    next.focus();

    await fireEvent.click(next);
    await fireEvent.click(next);

    expect(document.activeElement).toBe(next);
    expect(next.getAttribute("aria-disabled")).toBe("true");
    expect(next.hasAttribute("disabled")).toBe(false);
  });

  it("viewer_closes_when_shown_asset_disappears", async () => {
    const app = open(three());
    const { listbox, options } = await tiles();
    await fireEvent.click(present(options[1]));
    await screen.findByRole("dialog");

    app.replaceItems([asset(1), asset(3)]);

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
  });
});
