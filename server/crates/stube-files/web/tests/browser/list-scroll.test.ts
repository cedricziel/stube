import { waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { mount } from "../../test/mount.ts";
import {
  HOME,
  SPACES,
  childrenPath,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "../../test/fixtures.ts";

const ROOT = node(HOME, "");
const SUB = node(folderId(3), "Archive");
const FILES = Array.from({ length: 450 }, (_, i) =>
  node(fileId(1000 + i), `file-${String(i).padStart(3, "0")}.txt`),
);
const ALL = [SUB, ...FILES];
const LAST = "file-449.txt";
const SECOND = childrenPath(HOME, "&cursor=p2");
const THIRD = childrenPath(HOME, "&cursor=p3");

const pageOf = (items: typeof ALL, next_cursor: string | null) => ({
  items,
  next_cursor,
  state: "s1",
});

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** The window at a size, with a folder the server answers in three pages. */
async function open(width: number, height: number) {
  await page.viewport(width, height);
  // The window the shell gives a module: a box of a fixed height around the mount point.
  const box = document.createElement("div");
  box.style.cssText =
    "display: grid; grid-template-rows: minmax(0, 1fr); height: 100vh";
  const el = document.createElement("div");
  box.append(el);
  document.body.replaceChildren(box);
  document.body.style.margin = "0";
  const ctx = filesContext({
    route: `/folder/${HOME}`,
    api: {
      ...SPACES,
      ...folder(SUB, [node(fileId(1), "old.txt")], [ROOT]),
      ...folder(ROOT, []),
      [childrenPath(HOME)]: pageOf(ALL.slice(0, 200), "p2"),
      [SECOND]: pageOf(ALL.slice(200, 400), "p3"),
      [THIRD]: pageOf(ALL.slice(400), null),
    },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const list = () => {
    const found = el.querySelector<HTMLElement>("[role=listbox]");
    if (!found) throw new Error("no list");
    return found;
  };
  await waitFor(() => {
    filled(list());
  });
  // The next page waits for a person who scrolls.
  await new Promise((resolve) => setTimeout(resolve, 100));
  expect(listed(ctx)).toEqual([childrenPath(HOME)]);
  return { el, ctx, list };
}

type Opened = Awaited<ReturnType<typeof open>>;

/** The pages of the folder that were asked for. */
const listed = (ctx: { calls: { api: string[] } }): string[] =>
  ctx.calls.api.filter((call) => call.startsWith(childrenPath(HOME)));

/** Waits until `next` is there, below `height`, the list's height before it was asked for. */
const grows = (
  { ctx, list }: Opened,
  next: string,
  height: number,
): Promise<void> =>
  waitFor(() => {
    expect(listed(ctx).at(-1)).toBe(next);
    // More than the one row that says that it is loading.
    expect(list().scrollHeight).toBeGreaterThan(height * 1.1);
    filled(list());
  });

/** The items inside the list's box, not merely in the DOM. */
function seen(list: HTMLElement): { position: number; box: DOMRect }[] {
  const view = list.getBoundingClientRect();
  return [...list.querySelectorAll("[role=option]")]
    .map((option) => ({
      position: Number(option.getAttribute("aria-posinset")),
      box: option.getBoundingClientRect(),
    }))
    .filter(({ box }) => box.bottom > view.top && box.top < view.bottom)
    .sort((a, b) => a.box.top - b.box.top);
}

/** Fails when any stretch of the list's box as tall as a row is empty. */
function filled(list: HTMLElement): void {
  const view = list.getBoundingClientRect();
  expect(view.height).toBeGreaterThan(100);
  const items = seen(list);
  expect(items.length).toBeGreaterThan(0);
  const row = Math.max(...items.map(({ box }) => box.height));
  let drawn = view.top;
  for (const { box } of items) {
    expect(box.top - drawn, "a blank stretch").toBeLessThan(row);
    drawn = Math.max(drawn, box.bottom);
  }
  expect(view.bottom - drawn, "blank at the bottom").toBeLessThan(row);
}

const names = (list: HTMLElement): string => list.textContent;

async function scrollsThrough(opened: Opened): Promise<void> {
  const { ctx, list } = opened;
  for (const next of [SECOND, THIRD]) {
    expect(listed(ctx)).not.toContain(next);
    const height = list().scrollHeight;
    list().scrollTop = height;
    await grows(opened, next, height);
  }
  list().scrollTop = list().scrollHeight / 2;
  await waitFor(() => {
    filled(list());
    const first = seen(list())[0]?.position;
    expect(first).toBeGreaterThan(150);
    expect(first).toBeLessThan(300);
  });
  // The last rows come from the third page of the listing.
  list().scrollTop = list().scrollHeight;
  await waitFor(() => {
    filled(list());
    expect(seen(list()).at(-1)?.position).toBe(ALL.length);
    expect(names(list())).toContain(LAST);
  });
  expect(listed(ctx)).toEqual([childrenPath(HOME), SECOND, THIRD]);
}

const SIZES = [
  ["a small window", 640, 420],
  ["a maximised window", 1600, 1000],
] as const;

describe("A long folder", () => {
  it.each(SIZES)(
    "draws_every_row_it_is_scrolled_to_in_%s",
    async (_, width, height) => {
      await scrollsThrough(await open(width, height));
    },
  );

  it.each(SIZES)(
    "draws_every_tile_in_the_grid_of_%s",
    async (_, width, height) => {
      const opened = await open(width, height);
      const { el, list } = opened;
      // A narrow pane keeps the view switch in More.
      const direct = el.querySelector<HTMLButtonElement>(
        'button[aria-label="Show as grid"]',
      );
      if (direct) direct.click();
      else {
        await userEvent.click(page.getByRole("button", { name: "More" }));
        await userEvent.click(
          page.getByRole("menuitem", { name: "Show as grid" }),
        );
      }
      await waitFor(() => {
        expect(list().querySelector(".tile")).not.toBeNull();
        filled(list());
      });
      await scrollsThrough(opened);
    },
  );

  it("follows_end_page_down_and_home", async () => {
    const opened = await open(1000, 600);
    const { list } = opened;
    const selected = () =>
      Number(
        list()
          .querySelector("[aria-selected=true]")
          ?.getAttribute("aria-posinset"),
      );
    list().focus();
    // End goes as far as the rows are loaded and brings the next ones.
    for (const [position, next] of [
      [200, SECOND],
      [400, THIRD],
      [ALL.length, undefined],
    ] as const) {
      const height = list().scrollHeight;
      await userEvent.keyboard("{End}");
      if (next) await grows(opened, next, height);
      await waitFor(() => {
        filled(list());
        expect(selected()).toBe(position);
        expect(seen(list()).map((item) => item.position)).toContain(position);
      });
    }
    expect(seen(list()).at(-1)?.position).toBe(ALL.length);
    await userEvent.keyboard("{Home}");
    await waitFor(() => {
      filled(list());
      expect(seen(list())[0]?.position).toBe(1);
    });
    await userEvent.keyboard("{PageDown}{PageDown}{PageDown}{PageDown}");
    await waitFor(() => {
      filled(list());
      const active = list().getAttribute("aria-activedescendant");
      const selected = list().querySelector("[aria-selected=true]");
      expect(selected?.id).toBe(active);
      expect(Number(selected?.getAttribute("aria-posinset"))).toBeGreaterThan(
        25,
      );
    });
  });

  it("draws_the_rows_a_window_gains_when_it_grows", async () => {
    const { list } = await open(640, 420);
    list().scrollTop = 6000;
    await waitFor(() => {
      filled(list());
    });
    await page.viewport(1600, 1000);
    await waitFor(() => {
      filled(list());
    });
  });

  it("keeps_its_place_when_you_come_back_to_it", async () => {
    const opened = await open(1000, 600);
    const { ctx, list } = opened;
    const height = list().scrollHeight;
    list().scrollTop = height;
    await grows(opened, SECOND, height);
    // Among the rows of the second page.
    list().scrollTop = 15_000;
    await waitFor(() => {
      filled(list());
    });
    const before = seen(list())[0]?.position;
    expect(before).toBeGreaterThan(300);

    ctx.navigate(`/folder/${SUB.id}`);
    await waitFor(() => {
      expect(names(list())).toContain("old.txt");
    });
    ctx.navigate(`/folder/${HOME}`);

    await waitFor(() => {
      filled(list());
      expect(list().scrollTop).toBe(15_000);
      expect(seen(list())[0]?.position).toBe(before);
    });
  });
});
