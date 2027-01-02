import { render } from "@testing-library/svelte";
import { expect, it } from "vitest";
import type { ApiAccess } from "@stube/sdk";
import AlbumCover from "../../src/AlbumCover.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

async function show(
  width: number,
  cover:
    string | null = "stube:photos:asset:01a2b519-71ee-7348-8375-98a210f9ff25",
): Promise<{ cover: DOMRect; people: Element | null }> {
  const container = document.createElement("div");
  container.style.width = `${String(width)}px`;
  document.body.replaceChildren(container);
  render(AlbumCover, {
    target: container,
    props: {
      api: {
        fetch: () => new Promise<Response>(() => undefined),
        mediaUrl: () =>
          "data:image/gif;base64,R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==",
      } as ApiAccess,
      title: "Summer",
      cover,
      contents: cover ? "Jul 12, 2026 · 2 photos" : "",
      people: ["Ada", "Bo"],
      everyone: false,
      narrow: width <= 480,
      empty: cover === null,
    },
  });
  await new Promise((resolve) => setTimeout(resolve, 100));
  const box = (selector: string): DOMRect => {
    const node = container.querySelector(selector);
    if (!node) throw new Error(`no ${selector}`);
    return node.getBoundingClientRect();
  };
  return {
    cover: box("[data-album-header]"),
    people: container.querySelector("[data-album-people]"),
  };
}

it("a_narrow_window_has_a_200_px_cover_without_the_people", async () => {
  const { cover, people } = await show(358);

  expect(cover.height).toBe(200);
  expect(people).toBeNull();
});

it("a_wide_window_has_the_people_on_a_256_px_cover", async () => {
  const { cover, people } = await show(900);

  expect(cover.height).toBe(256);
  expect(people?.getBoundingClientRect().bottom).toBeLessThanOrEqual(
    cover.bottom,
  );
});

it.each([358, 900])(
  "an_album_without_a_cover_has_a_low_top_at_%i_px",
  async (width) => {
    const { cover } = await show(width, null);

    expect(cover.height).toBeLessThan(100);
  },
);

it("the_title_takes_focus_from_the_page_without_a_ring", async () => {
  await show(900);
  const title = document.querySelector<HTMLElement>("[data-album-heading]");
  title?.focus({ focusVisible: true });

  expect(document.activeElement).toBe(title);
  if (!title) throw new Error("no title");
  const style = getComputedStyle(title);
  expect([style.outlineStyle, style.boxShadow]).toEqual(["none", "none"]);
});
