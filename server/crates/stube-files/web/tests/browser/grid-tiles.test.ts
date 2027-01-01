/** The large tiles of the grid (spec `files-web-frame`, "The grid shows large pictures"). */
import { waitFor } from "@testing-library/dom";
import { afterEach, expect, it } from "vitest";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SETTINGS,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";

const ITEMS = [
  node(folderId(5), "Holiday"),
  node(fileId(1), "Harbour.txt", { media_type: "text/plain" }),
  node(fileId(2), "Scanned invitation from the summer party.pdf", {
    media_type: "application/pdf",
    origin: "external",
  }),
  ...[3, 4, 5, 6, 7, 8, 9, 10, 11, 12].map((n) =>
    node(fileId(n), `Letter ${String(n)}.txt`, { media_type: "text/plain" }),
  ),
];

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.documentElement.style.removeProperty("--text-scale");
  document.body.replaceChildren();
});

/** The home folder as a grid; `bar` is the width of a scrollbar that takes room. */
let go: (path: string) => void = () => undefined;
async function grid(
  width: number,
  scale = 1,
  bar = 0,
  items = ITEMS,
  more = {},
): Promise<HTMLElement> {
  await page.viewport(width, 700);
  document.documentElement.style.setProperty("--text-scale", String(scale));
  localStorage.clear();
  document.body.style.margin = "0";
  const el = document.createElement("div");
  el.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 700px";
  el.append(document.createElement("div"));
  document.body.append(el);
  if (bar > 0) {
    const style = document.createElement("style");
    style.textContent = `.collection::-webkit-scrollbar { width: ${String(bar)}px }`;
    document.body.append(style);
  }
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      ...folder(node(HOME, ""), items),
      ...more,
      [SETTINGS]: { household: {}, account: { default_view: "grid" } },
    },
  });
  go = (path) => {
    ctx.navigate(path);
  };
  const handle = mount(el.firstElementChild as HTMLElement, ctx);
  cleanup.push(() => handle.unmount());
  await waitFor(() => {
    expect(el.querySelectorAll(".tile").length).toBeGreaterThan(3);
  });
  return el;
}

const box = (el: Element | null | undefined): DOMRect => {
  if (!el) throw new Error("not drawn");
  return el.getBoundingClientRect();
};

it.each([
  [320, 1, 0, 120],
  [320, 2, 0, 120],
  [320, 1, 15, 110],
  [768, 1, 0, 160],
  [768, 2, 0, 160],
  [1010, 1, 15, 160],
  [1250, 1, 15, 160],
  [1280, 1, 0, 160],
  [1280, 2, 0, 160],
])(
  "a_tile_is_large_at_%i_px_with_text_%i_and_a_%i_px_scrollbar",
  async (width, scale, bar, least) => {
    const el = await grid(width, scale, bar);
    const tiles = [...el.querySelectorAll<HTMLElement>(".tile")];
    const tops = tiles.map((tile) => Math.round(box(tile).top));
    const columns = tops.filter((top) => top === tops[0]).length;
    expect(columns).toBeGreaterThanOrEqual(2);
    for (const tile of tiles) {
      const cell = box(tile.closest("[role=option]"));
      const area = box(tile.querySelector(".glyph"));
      expect(area.width).toBeGreaterThanOrEqual(least);
      expect(area.width / area.height).toBeGreaterThan(1.2);
      expect(area.width / area.height).toBeLessThan(1.45);
      // Room on every side for the selection and the focus ring.
      for (const part of tile.querySelectorAll(".glyph, .name, .said")) {
        const inner = box(part);
        expect(inner.top - cell.top).toBeGreaterThanOrEqual(4);
        expect(cell.bottom - inner.bottom).toBeGreaterThanOrEqual(4);
        expect(inner.left - cell.left).toBeGreaterThanOrEqual(8);
        expect(cell.right - inner.right).toBeGreaterThanOrEqual(8);
      }
      // No more than the second line of a short name is empty.
      const line = Number.parseFloat(getComputedStyle(tile).lineHeight);
      expect(cell.height - area.height).toBeLessThanOrEqual(
        2 * line + 24 + (bar > 0 ? 8 : 0),
      );
      expect(box(tile.querySelector("svg")).width).toBeGreaterThanOrEqual(40);
    }
  },
);

it("the_area_of_a_selected_tile_stands_out_from_the_selection", async () => {
  const el = await grid(768);
  for (const item of ITEMS.slice(0, 2)) {
    const tile = el.querySelector<HTMLElement>(`[data-node="${item.id}"]`);
    tile?.click();
    await waitFor(() => {
      const option = tile?.closest("[role=option]");
      expect(option?.getAttribute("aria-selected")).toBe("true");
      const area = tile?.querySelector(".glyph");
      if (!option || !area) throw new Error("no tile");
      expect(getComputedStyle(area).backgroundColor).not.toBe(
        getComputedStyle(option).backgroundColor,
      );
    });
  }
});

it("a_grid_is_where_it_was_after_a_folder_was_open", async () => {
  const many = Array.from({ length: 60 }, (_, n) =>
    node(folderId(100 + n), `Folder ${String(100 + n)}`),
  );
  const opened = many[40];
  if (!opened) throw new Error("no folder");
  const el = await grid(
    768,
    1,
    0,
    many,
    folder(opened, [node(fileId(1), "Map.txt")], [node(HOME, "")]),
  );
  const list = () => el.querySelector<HTMLElement>("[role=listbox]");
  const at = 900;
  list()?.scrollTo({ top: at });
  await waitFor(() => {
    expect(list()?.scrollTop).toBe(at);
  });
  await new Promise((resolve) => setTimeout(resolve, 100));
  go(`/folder/${opened.id}`);
  await waitFor(() => {
    expect(el.querySelector(`[data-node="${fileId(1)}"]`)).not.toBeNull();
  });
  go(`/folder/${HOME}`);
  await waitFor(() => {
    expect(Math.round(list()?.scrollTop ?? 0)).toBe(at);
  });
});
