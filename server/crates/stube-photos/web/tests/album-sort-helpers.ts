import { expect } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";

import { polyfillDialog } from "./dialog-polyfill.ts";
import { detailOf, json, photo, problem } from "./albums-helpers.ts";
import { UUID_A, type Sent } from "./album-edit-helpers.ts";

/** What each sort puts first: the photos by number, as the server lists them. */
export const ORDER: Record<string, readonly number[]> = {
  taken_desc: [4, 3, 2, 1],
  taken_asc: [1, 2, 3, 4],
  added_desc: [3, 1, 4, 2],
};

export const NEWEST = "Newest taken first";
export const OLDEST = "Oldest taken first";
export const ADDED = "Recently added first";

/** One read of the album's photos: the cursor it carried, its signal and the sort it was read at. */
export interface PhotoRead {
  readonly cursor: string | null;
  readonly signal: AbortSignal | null | undefined;
  readonly sort: string;
}

export interface SortServerOptions {
  /** How many photos a page holds; the rest follow behind a cursor. */
  readonly pageSize?: number;
  /** Delays a read of photos, which is answered as the sort was when it was asked. */
  readonly hold?: (read: PhotoRead) => Promise<void> | undefined;
  /** Delays a PATCH, which is applied when it is let go. */
  readonly holdPatch?: (count: number) => Promise<void> | undefined;
  /** Answers a read of photos instead of the server; `count` is the number of such reads so far. */
  readonly failRead?: (read: PhotoRead, count: number) => Response | undefined;
  /** Answers a PATCH instead of the server. */
  readonly failPatch?: (count: number) => Response | undefined;
}

/**
 * A server with one album that lists its photos in the album's sort, and holds `If-Match` against
 * its revision. A cursor belongs to the sort it was made in: another sort refuses it.
 */
export function sortServer(options: SortServerOptions = {}) {
  const state = {
    title: "Album 1",
    description: "By the sea",
    sort: "taken_desc",
    revision: 1,
  };
  const patches: Sent[] = [];
  const reads: PhotoRead[] = [];
  const size = options.pageSize ?? 10;
  const page = (sort: string, cursor: string | null) => {
    const order = ORDER[sort] ?? [];
    const [made, at] =
      cursor === null
        ? [sort, "0"]
        : (cursor.split(":").slice(1) as [string, string]);
    if (made !== sort) return staleCursorProblem();
    const from = Number(at);
    const items = order.slice(from, from + size).map((n) => photo(n));
    const next =
      from + size < order.length ? `cur:${sort}:${String(from + size)}` : null;
    return json({ items, next_cursor: next });
  };
  const read = () =>
    detailOf(1, { ...state, updated_at: "2026-07-12T11:00:00Z" });
  return {
    state,
    patches,
    reads,
    options: {
      detail: () => json(read()),
      other: (url: URL, init?: RequestInit) => {
        if (
          !url.pathname.endsWith(UUID_A) &&
          !url.pathname.endsWith(`${UUID_A}/assets`)
        )
          return undefined;
        if (
          url.pathname.endsWith("/assets") &&
          (init?.method ?? "GET") === "GET"
        ) {
          const seen: PhotoRead = {
            cursor: url.searchParams.get("cursor"),
            signal: init?.signal,
            sort: state.sort,
          };
          reads.push(seen);
          const wait = options.hold?.(seen);
          const answer =
            options.failRead?.(seen, reads.length) ??
            page(seen.sort, seen.cursor);
          return wait === undefined ? answer : wait.then(() => answer);
        }
        if (init?.method !== "PATCH") return undefined;
        const headers = new Headers(init.headers);
        const sent = {
          ifMatch: headers.get("if-match"),
          key: headers.get("idempotency-key"),
          raw: typeof init.body === "string" ? init.body : "",
        };
        patches.push(sent);
        const failed = options.failPatch?.(patches.length);
        if (failed) return failed;
        const apply = (): Response => {
          if (sent.ifMatch !== `"${String(state.revision)}"`)
            return problem(
              "Precondition failed",
              412,
              "urn:stube:problem:precondition-failed",
            );
          Object.assign(state, JSON.parse(sent.raw) as object);
          state.revision += 1;
          return json(read());
        };
        const wait = options.holdPatch?.(patches.length);
        return wait === undefined ? apply() : wait.then(apply);
      },
    },
  };
}

/** What the server answers for a cursor made in another sort: a 400 validation of `/cursor`. */
export const staleCursorProblem = (): Response =>
  new Response(
    JSON.stringify({
      type: "urn:stube:problem:validation",
      title: "Validation failed",
      status: 400,
      errors: [
        { pointer: "/cursor", detail: "That cursor is for another sort" },
      ],
    }),
    { status: 400, headers: { "content-type": "application/problem+json" } },
  );

/** The held half of a promise the test lets go of. */
export function gate() {
  let release: () => void = () => undefined;
  const promise = new Promise<void>((done) => {
    release = done;
  });
  return { promise, release };
}

export const sortBox = (dialog: HTMLElement) =>
  within(dialog).getByRole("combobox", { name: "Sort photos" });
export const chooseSort = async (
  dialog: HTMLElement,
  label: string,
): Promise<void> => {
  await fireEvent.click(sortBox(dialog));
  await fireEvent.click(within(dialog).getByRole("option", { name: label }));
};

/** The photos on screen, by number, in the order they are shown. */
export const shown = (): number[] =>
  within(screen.getByRole("listbox", { name: "Photos in this album" }))
    .getAllByRole("option")
    .map((tile) => Number(tile.id.slice(-12)));
export const shownAs = (order: readonly number[]) =>
  waitFor(() => {
    expect(shown()).toEqual(order);
  });
export const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 5; turn += 1)
    await new Promise((done) => setTimeout(done, 0));
};

/** The Edit dialog needs a `<dialog>`, and the select scrolls its active option into view. */
export function polyfillSortScreen(): void {
  polyfillDialog();
  Element.prototype.scrollIntoView = () => undefined;
}
