import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import type { ApiAccess } from "@stube/sdk";
import AlbumCover from "../../src/AlbumCover.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

async function show(
  width: number,
): Promise<{ cover: DOMRect; people: DOMRect }> {
  const container = document.createElement("div");
  container.style.width = `${String(width)}px`;
  document.body.replaceChildren(container);
  render(AlbumCover, {
    target: container,
    props: {
      api: {
        fetch: () => new Promise<Response>(() => undefined),
        mediaUrl: () => "data:,",
      } as ApiAccess,
      title: "Summer",
      cover: null,
      contents: "Jul 12, 2026 · 2 photos",
      people: ["Ada", "Bo"],
      everyone: false,
    },
  });
  await new Promise((resolve) => setTimeout(resolve, 100));
  const box = (selector: string): DOMRect => {
    const node = container.querySelector(selector);
    if (!node) throw new Error(`no ${selector}`);
    return node.getBoundingClientRect();
  };
  return { cover: box("[data-album-header]"), people: box(".people") };
}

it("a_narrow_window_has_the_people_under_a_200_px_cover", async () => {
  const { cover, people } = await show(358);

  expect(cover.height).toBe(200);
  expect(people.top).toBeGreaterThanOrEqual(cover.bottom);
});

it("a_wide_window_has_the_people_on_a_256_px_cover", async () => {
  const { cover, people } = await show(900);

  expect(cover.height).toBe(256);
  expect(people.bottom).toBeLessThanOrEqual(cover.bottom);
});

it("the_title_takes_focus_from_the_page_without_a_ring", async () => {
  await show(900);
  const title = document.querySelector<HTMLElement>("[data-album-heading]");
  title?.focus({ focusVisible: true });

  expect(document.activeElement).toBe(title);
  if (!title) throw new Error("no title");
  const style = getComputedStyle(title);
  expect([style.outlineStyle, style.boxShadow]).toEqual(["none", "none"]);
});
