import { SvelteSet } from "svelte/reactivity";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { ApiAccess } from "@stube/sdk";
import PhotoTile from "../src/PhotoTile.svelte";
import {
  assetLabel,
  thumbnailUrl,
  type TimelineAsset,
} from "../src/timeline.ts";

const asset: TimelineAsset = {
  id: "stube:photos:asset:00000000-0000-7000-8000-000000000007",
  taken_local: "2026-07-12 10:00:00.0",
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
};
const api = {
  fetch: () => Promise.reject(new Error("unused")),
  mediaUrl: (path: string) => path,
} as ApiAccess;
const place = { top: 120, left: 25, width: 25, height: 90 };

const tile = () => screen.getByRole("option");

describe("PhotoTile", () => {
  it("tile_is_an_option_with_the_asset_id_label_and_place", () => {
    render(PhotoTile, {
      asset,
      api,
      failed: new SvelteSet<string>(),
      ...place,
    });

    expect(tile().id).toBe("asset-00000000-0000-7000-8000-000000000007");
    expect(tile().getAttribute("aria-label")).toBe(assetLabel(asset));
    expect(tile().getAttribute("aria-selected")).toBe("false");
    expect(tile().getAttribute("tabindex")).toBe("-1");
    expect(tile().style.top).toBe("120px");
    expect(tile().style.left).toBe("25%");
    expect(tile().style.width).toBe("25%");
    expect(tile().style.height).toBe("90px");
    expect(screen.getByRole("img").getAttribute("src")).toBe(
      thumbnailUrl(api, asset),
    );
  });

  it("tile_shows_the_selection_mark_only_while_selecting", () => {
    const view = render(PhotoTile, {
      asset,
      api,
      failed: new SvelteSet<string>(),
      ...place,
    });
    expect(tile().querySelector(".mark")).toBeNull();

    void view.rerender({ selecting: true, picked: true });

    expect(tile().querySelector(".mark svg")).not.toBeNull();
    expect(tile().getAttribute("aria-selected")).toBe("true");
    expect(tile().classList.contains("selected")).toBe(true);
  });

  it("tile_marks_the_active_photo", () => {
    render(PhotoTile, {
      asset,
      api,
      failed: new SvelteSet<string>(),
      ...place,
      active: true,
    });

    expect(tile().classList.contains("active")).toBe(true);
  });

  it("tile_falls_back_when_the_thumbnail_fails_and_stays_failed", async () => {
    const failed = new SvelteSet<string>();
    const first = render(PhotoTile, { asset, api, failed, ...place });

    await fireEvent.error(screen.getByRole("img"));

    await waitFor(() => {
      expect(tile().textContent).toContain("Preview unavailable");
    });
    expect(screen.queryByRole("img")).toBeNull();
    expect(tile().getAttribute("aria-label")).toBe(
      `${assetLabel(asset)}, preview unavailable`,
    );
    first.unmount();

    render(PhotoTile, { asset, api, failed, ...place });

    expect(tile().textContent).toContain("Preview unavailable");
  });

  it("tile_starts_failed_when_its_thumbnail_failed_before", () => {
    const failed = new SvelteSet<string>([thumbnailUrl(api, asset)]);
    render(PhotoTile, { asset, api, failed, ...place });
    expect(tile().textContent).toContain("Preview unavailable");
  });

  it("marks_a_video_and_a_favourite", () => {
    render(PhotoTile, {
      asset: { ...asset, kind: "video", duration_ms: 65_000, favourite: true },
      api,
      failed: new SvelteSet<string>(),
      ...place,
    });

    expect(tile().querySelector(".badge.video")?.textContent.trim()).toBe(
      "1:05",
    );
    expect(tile().querySelector(".badge.favourite")).not.toBeNull();
    expect(tile().getAttribute("aria-label")).toContain(", 1:05, favourite");
  });
});
