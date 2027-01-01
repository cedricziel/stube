import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { expect } from "vitest";
import { ALBUMS_PATH } from "../src/albums.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  pageOf,
} from "./albums-helpers.ts";
import {
  A,
  REMOVE,
  day,
  grid,
  held,
  label,
  settle,
} from "./album-remove-helpers.ts";

export { A, day, grid, held, label, settle };

type Answer = Response | Promise<Response> | undefined;

/** The album `n`'s global id. */
export const albumId = (n: number): string => album(n).id;

/**
 * A household's albums as the server lists them: newest change first, in pages of `pageSize`, each
 * with the count the owner's listing gives it. Album 1 holds the photos `photos` and takes
 * `POST …/assets/remove` as the server does; a removal that removes something moves it to the top
 * of the list and sets its count by `countAfter`, which is the server's to decide (hidden photos and
 * paired clips are withheld, so it is not the count minus what was removed).
 */
export function server(
  options: {
    albums?: number;
    /** Where the screen starts; the albums list by default. */
    path?: string;
    pageSize?: number;
    /** The order of the list at the start, by album number; default 1, 2, 3 … */
    order?: number[];
    photos?: number[];
    /** The photos the album shows when they differ from the ones the server holds. */
    shown?: number[];
    count?: number;
    /** Where album 1 sits after a removal that removed something (0, the top, by default). */
    landsAt?: number;
    countAfter?: (removed: number, count: number) => number;
    /** Answers a list read first; `n` counts the reads so far, this one included. */
    list?: (n: number, url: URL) => Answer;
    /** Answers a remove request first; `n` counts them so far. */
    remove?: (n: number) => Answer;
    /** Holds the answer of remove request `n` until the promise settles; a rejection is a network error. */
    after?: (n: number) => Promise<void> | undefined;
    /** Answers the read of album 1; `n` counts them so far. */
    detail?: (n: number) => Answer;
  } = {},
) {
  const total = options.albums ?? 1;
  const pageSize = options.pageSize ?? 50;
  const order = options.order
    ? [...options.order]
    : Array.from({ length: total }, (_, i) => i + 1);
  const present = [...(options.photos ?? [1, 2, 3])];
  const counts: Record<number, number> = {};
  for (const n of order)
    counts[n] = n === 1 ? (options.count ?? present.length) : 100 + n;
  const titles: Record<number, string> = {};
  const lists: string[] = [];
  const removes: string[] = [];
  const signals: (AbortSignal | null | undefined)[] = [];
  let details = 0;
  let revision = 1;

  const moveTo = (n: number, position: number): void => {
    order.splice(order.indexOf(n), 1);
    order.splice(position, 0, n);
  };
  const summary = (n: number) =>
    album(n, { count: counts[n], ...(titles[n] ? { title: titles[n] } : {}) });

  const app = open(options.path ?? ALBUMS_PATH, {
    albums: (url, n) => {
      if (url.searchParams.get("filter") === "shared") return pageOf([]);
      lists.push(url.searchParams.get("cursor") ?? "");
      const scripted = options.list?.(n, url);
      if (scripted) return scripted;
      const offset = Number((url.searchParams.get("cursor") ?? "c0").slice(1));
      const page = order.slice(offset, offset + pageSize).map(summary);
      return pageOf(
        page,
        offset + pageSize < order.length
          ? `c${String(offset + pageSize)}`
          : null,
      );
    },
    detail: () => {
      details += 1;
      return (
        options.detail?.(details) ??
        json(
          detailOf(1, {
            revision,
            title: titles[1] ?? "Album 1",
            cover: asset(1),
          }),
        )
      );
    },
    assets: () => pageOf((options.shown ?? present).map(day)),
    other: (url, init) => {
      if (url.pathname !== REMOVE || init?.method !== "POST") return undefined;
      const raw = typeof init.body === "string" ? init.body : "";
      removes.push(raw);
      signals.push(init.signal);
      const scripted = options.remove?.(removes.length);
      if (scripted) return scripted;
      const respond = (): Response => {
        const wanted = (JSON.parse(raw) as { assets: string[] }).assets;
        const removed = wanted.filter((id) =>
          present.some((n) => asset(n) === id),
        );
        for (const id of removed)
          present.splice(
            present.findIndex((n) => asset(n) === id),
            1,
          );
        if (removed.length > 0) {
          counts[1] =
            options.countAfter?.(removed.length, counts[1] ?? 0) ??
            (counts[1] ?? 0) - removed.length;
          revision += 1;
          moveTo(1, options.landsAt ?? 0);
        }
        return json({
          removed,
          skipped: wanted
            .filter((id) => !removed.includes(id))
            .map((id) => ({ id, reason: "not-found" })),
        });
      };
      const waiting = options.after?.(removes.length);
      return waiting ? waiting.then(respond) : respond();
    },
  });
  return {
    app,
    present,
    lists,
    removes,
    signals,
    order,
    /** Puts album 1 at `position` of the list. */
    place(position: number) {
      moveTo(1, Math.min(position, order.length - 1));
    },
    setTitle(n: number, title: string) {
      titles[n] = title;
    },
    setCount(n: number, count: number) {
      counts[n] = count;
    },
    details: () => details,
  };
}

export const tileOf = (n: number): HTMLElement => {
  const found = document.querySelector<HTMLElement>(
    `[data-album-id="${albumId(n)}"]`,
  );
  if (!found) throw new Error(`no tile for album ${String(n)}`);
  return found;
};
export const countOf = (n: number): string =>
  (tileOf(n).querySelector(".count")?.textContent ?? "")
    .replace(/\s+/g, " ")
    .trim();
export const titlesShown = (): string[] =>
  [...document.querySelectorAll(".tile .title")].map(
    (node) => node.textContent,
  );
export const tileIds = (): string[] =>
  [...document.querySelectorAll<HTMLElement>("[data-album-id]")].map(
    (node) => node.getAttribute("data-album-id") ?? "",
  );

/** The list on screen, then album 1 opened from its tile; resolves with the photo grid. */
export async function openFirstAlbum(): Promise<HTMLElement> {
  await screen.findByRole("heading", { level: 1, name: "Albums" });
  await waitFor(() => {
    expect(
      document.querySelector(`[data-album-id="${albumId(1)}"]`),
    ).not.toBeNull();
  });
  await fireEvent.click(tileOf(1));
  return grid();
}

export const backToList = async (): Promise<void> => {
  await fireEvent.click(screen.getByRole("button", { name: "Back to Albums" }));
  await screen.findByRole("heading", { level: 1, name: "Albums" });
};

export const removeInViewer = async (
  position: number,
  photo: number,
): Promise<void> => {
  const list = await grid();
  for (let step = 1; step < position; step += 1)
    await fireEvent.keyDown(list, { key: "ArrowRight" });
  await fireEvent.keyDown(list, { key: "Enter" });
  const view = await screen.findByRole("dialog", { name: label(photo) });
  await fireEvent.click(
    within(view).getByRole("button", { name: "Remove from album" }),
  );
  await waitFor(() => {
    expect(screen.queryByRole("dialog", { name: label(photo) })).toBeNull();
  });
  const left = screen.queryByRole("dialog");
  if (left)
    await fireEvent.click(within(left).getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
};

/** Opens the viewer on photo `photo` at `position` and presses Remove, without waiting for the answer. */
export const startRemoval = async (
  position: number,
  photo: number,
): Promise<HTMLElement> => {
  const list = await grid();
  for (let step = 1; step < position; step += 1)
    await fireEvent.keyDown(list, { key: "ArrowRight" });
  await fireEvent.keyDown(list, { key: "Enter" });
  const view = await screen.findByRole("dialog", { name: label(photo) });
  await fireEvent.click(
    within(view).getByRole("button", { name: "Remove from album" }),
  );
  return view;
};

export const closeViewer = async (): Promise<void> => {
  const open = screen.queryByRole("dialog");
  if (open)
    await fireEvent.click(within(open).getByRole("button", { name: "Close" }));
  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
};

/** The tiles that say "Updating count…": none may be left once nothing is out or being read. */
export const placeholders = (): number =>
  [...document.querySelectorAll(".tile .count")].filter(
    (node) =>
      node.textContent.replace(/\s+/g, " ").trim() === "Updating count…",
  ).length;
