import { SvelteSet } from "svelte/reactivity";
import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import type { ApiAccess } from "@stube/sdk";
import PhotoTile from "../../src/PhotoTile.svelte";
import { thumbnailUrl, type TimelineAsset } from "../../src/timeline.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const asset: TimelineAsset = {
  id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
  taken_local: "2026-07-12 10:00:00.0",
  w: null,
  h: null,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
};

it("says_the_whole_of_it_in_a_tile_of_a_phone", () => {
  // Three across on a 390 px window.
  const container = document.createElement("div");
  container.style.cssText = "position:relative;width:114px;height:114px";
  document.body.replaceChildren(container);
  const api = {
    fetch: () => new Promise<Response>(() => undefined),
    mediaUrl: () => "data:,",
  } as ApiAccess;
  render(PhotoTile, {
    target: container,
    props: {
      asset,
      api,
      failed: new SvelteSet([thumbnailUrl(api, asset)]),
      top: 0,
      left: 0,
      width: 100,
      height: 114,
      corners: "0",
    },
  });

  const label = container.querySelector<HTMLElement>(".unavailable-label");
  if (!label) throw new Error("no label");
  expect(label.textContent).toBe("Preview unavailable");
  expect(label.scrollWidth).toBeLessThanOrEqual(label.clientWidth);
  const box = label.getBoundingClientRect();
  const tile = container.getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(tile.left);
  expect(box.right).toBeLessThanOrEqual(tile.right);
  expect(getComputedStyle(label).textAlign).toBe("center");
});
