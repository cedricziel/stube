/**
 * A folder read page by page (files-long-folders): the first page shows at once, the next ones
 * follow as the list is scrolled, and only one request runs at a time.
 */
import type { ApiAccess } from "@stube/sdk";
import {
  type FileNode,
  MAX_PLACED,
  type PlacedNode,
  listPage,
  placeChildren,
} from "./api.ts";
import type { SortKey } from "./format.ts";

export interface Order {
  readonly sort: SortKey;
  readonly descending: boolean;
}

/** Whether the rows after the loaded ones wait, are on their way, or failed to come. */
export type More = "idle" | "loading" | "failed";

export interface Listed {
  readonly items: readonly FileNode[];
  /** The space's change state when the first page was read. */
  readonly state: string;
  /** The first page held the whole folder, so its rows may be sorted here. */
  readonly whole: boolean;
  /** Undefined once every row is loaded. */
  readonly more: More | undefined;
}

/** The rows of a folder that was left, to show again on the way back. */
export interface Kept {
  readonly folder: string;
  readonly listed: Listed;
  readonly order: Order;
  readonly cursor: string | null;
  readonly pages: number;
  readonly unplaced: readonly string[];
}

export class Listing {
  readonly #api: ApiAccess;
  readonly folder: string;
  readonly #signal: AbortSignal;
  readonly #onChange: (listed: Listed) => void;
  #order: Order;
  /** The order the loaded rows are in; `#order` runs ahead of it while a new one loads. */
  #shown: Order;
  #listed: Listed = { items: [], state: "", whole: false, more: undefined };
  #cursor: string | null = null;
  #pages = 0;
  /** The request that runs; a newer read of the folder cancels it. */
  #run: AbortController | undefined;
  #page: Promise<void> | undefined;
  #latest: Promise<void> | undefined;
  #refreshing: Promise<void> | undefined;
  #queued: Promise<void> | undefined;
  /** Changed rows that stand after the loaded ones, or beside a row that came meanwhile. */
  #unplaced: readonly string[] = [];

  /** `onChange` hears of pages, refreshes and edits; after `start` and `reorder` read `listed`. */
  constructor(
    api: ApiAccess,
    folder: string,
    order: Order,
    signal: AbortSignal,
    onChange: (listed: Listed) => void,
  ) {
    this.#api = api;
    this.folder = folder;
    this.#order = order;
    this.#shown = order;
    this.#signal = signal;
    this.#onChange = onChange;
  }

  get listed(): Listed {
    return this.#listed;
  }

  /** The order of the rows, which a failed `reorder` leaves as it was. */
  get order(): Order {
    return this.#order;
  }

  has(id: string): boolean {
    return this.#listed.items.some((item) => item.id === id);
  }

  keep(): Kept {
    return {
      folder: this.folder,
      listed: {
        ...this.#listed,
        more: this.#cursor === null ? undefined : "idle",
      },
      order: this.#shown,
      cursor: this.#cursor,
      pages: this.#pages,
      unplaced: this.#unplaced,
    };
  }

  /** Shows `kept` instead of a first page; false when its rows are in another order. */
  resume(kept: Kept): boolean {
    if (!kept.listed.whole && !same(kept.order, this.#order)) return false;
    this.#listed = kept.listed;
    this.#cursor = kept.cursor;
    this.#pages = kept.pages;
    this.#unplaced = kept.unplaced;
    return true;
  }

  /**
   * Reads the first `pages` pages; the rows of before stay until all of them are there. A read
   * that a newer one replaces ends with it.
   */
  start(pages = 1): Promise<void> {
    const read: Promise<void> = this.#read(pages).catch((error: unknown) => {
      if (this.#signal.aborted || this.#latest === read) throw error;
      return this.#latest;
    });
    this.#latest = read;
    return read;
  }

  async #read(pages: number): Promise<void> {
    const order = this.#order;
    this.#run?.abort();
    this.#page = undefined;
    if (this.#listed.more === "loading") this.#set({ more: "idle" });
    const run = new AbortController();
    this.#run = run;
    const signal = AbortSignal.any([this.#signal, run.signal]);
    try {
      let items: readonly FileNode[] = [];
      let state = "";
      let cursor: string | null = null;
      let read = 0;
      do {
        const page = await listPage(
          this.#api,
          this.folder,
          order,
          cursor,
          signal,
        );
        signal.throwIfAborted();
        if (read === 0) state = page.state;
        items = joined(items, page.items);
        cursor = page.next_cursor;
        read += 1;
      } while (cursor !== null && read < pages);
      this.#cursor = cursor;
      this.#pages = read;
      this.#unplaced = [];
      this.#shown = order;
      this.#listed = {
        items,
        state,
        whole: read === 1 && cursor === null,
        more: cursor === null ? undefined : "idle",
      };
    } finally {
      if (this.#run === run) this.#run = undefined;
    }
  }

  /**
   * Reads as many pages again as were loaded. Requests that come during a refresh share the
   * one after it, so uploads that finish quickly neither cancel it nor hold up scrolling.
   */
  refresh(): Promise<void> {
    if (!this.#refreshing)
      return (this.#refreshing = this.#reread().finally(() => {
        this.#refreshing = undefined;
      }));
    return (this.#queued ??= this.#refreshing
      .catch(() => undefined)
      // The list may ask for its next page first.
      .then(() => new Promise((resolve) => setTimeout(resolve)))
      .then(() => {
        this.#queued = undefined;
        return this.refresh();
      }));
  }

  async #reread(): Promise<void> {
    await this.#page;
    await this.start(Math.max(1, this.#pages));
    this.#onChange(this.#listed);
  }

  /** Reads the first page in another order; false when `listed` did not change for it. */
  async reorder(order: Order): Promise<boolean> {
    if (same(order, this.#order)) return false;
    this.#order = order;
    if (this.#listed.whole) return false;
    try {
      await this.start();
      return this.#order === order;
    } catch (error) {
      if (this.#order !== order) return false;
      this.#order = this.#shown;
      throw error;
    }
  }

  /** Reads the next page, unless something is being read or nothing is left. */
  more(): Promise<void> {
    if (this.#page) return this.#page;
    if (this.#cursor === null || this.#run) return Promise.resolve();
    return (this.#page = this.#next(this.#cursor));
  }

  /** Those of `ids` that are in the folder, also where their rows are not loaded. */
  async holds(ids: readonly string[]): Promise<ReadonlySet<string>> {
    const known = new Set(ids.filter((id) => this.has(id)));
    if (this.#cursor === null) return known;
    const rest = ids.filter((id) => !known.has(id));
    for (const { id } of await this.#place(rest, this.#signal)) known.add(id);
    return known;
  }

  /** Reads on until `id` is loaded; false when it is not in the folder or does not come. */
  async seek(id: string): Promise<boolean> {
    if (!(await this.holds([id])).has(id)) return false;
    for (;;) {
      if (this.has(id)) return true;
      if (this.#cursor === null || !(await this.#advance())) return false;
    }
  }

  /**
   * Brings the rows in line with changes up to `state` without listing the folder again: rows
   * that are `gone` or no longer here leave, changed and new ones go where the server lists
   * them. False when that takes more requests than a refresh, or a place is not known.
   */
  async update(
    changed: readonly string[],
    gone: readonly string[],
    state?: string,
  ): Promise<boolean> {
    // One read at a time; a page that is on its way may hold a row as it was.
    while (this.#run)
      await (this.#page ?? this.#latest?.catch(() => undefined));
    const lost = new Set(gone);
    // What changed elsewhere may be in a folder listed here, whose count of items follows.
    const folders = this.#listed.items
      .filter(({ kind }) => kind === "folder")
      .map(({ id }) => id);
    const ids = [
      ...new Set([...changed, ...this.#unplaced, ...folders]),
    ].filter((id) => !lost.has(id));
    if (Math.ceil(ids.length / MAX_PLACED) > Math.max(1, this.#pages))
      return false;
    const run = new AbortController();
    this.#run = run;
    const read = this.#place(ids, AbortSignal.any([this.#signal, run.signal]));
    this.#latest = read.then(
      () => undefined,
      () => undefined,
    );
    let placed: readonly PlacedNode[];
    try {
      placed = await read;
    } catch (error) {
      // A new sort or a refresh took over, and it reads what changed.
      if (this.#signal.aborted || !run.signal.aborted) throw error;
      return true;
    } finally {
      if (this.#run === run) this.#run = undefined;
    }
    if (run.signal.aborted) return true;
    const merged = merge(
      this.#listed.items,
      new Set([...ids, ...gone]),
      placed,
    );
    if (!merged || (this.#cursor === null && merged.unplaced.length > 0))
      return false;
    this.#unplaced = merged.unplaced;
    this.#set({ items: merged.items, ...(state !== undefined && { state }) });
    return true;
  }

  async #place(
    ids: readonly string[],
    signal: AbortSignal,
  ): Promise<readonly PlacedNode[]> {
    const placed: PlacedNode[] = [];
    for (let from = 0; from < ids.length; from += MAX_PLACED)
      placed.push(
        ...(await placeChildren(
          this.#api,
          this.folder,
          ids.slice(from, from + MAX_PLACED),
          this.#order,
          signal,
        )),
      );
    return placed;
  }

  /** Reads every page that is left; false when one failed or `signal` ended it. */
  async all(signal: AbortSignal): Promise<boolean> {
    while (this.#cursor !== null) {
      if (signal.aborted || !(await this.#advance())) return false;
    }
    return !signal.aborted && !this.#signal.aborted;
  }

  /** Reads the next page, or waits for the read that is in its way; false when it cannot go on. */
  async #advance(): Promise<boolean> {
    if (this.#run && !this.#page) await this.#latest?.catch(() => undefined);
    else await this.more();
    return !this.#signal.aborted && this.#listed.more !== "failed";
  }

  /** Changes the loaded rows, such as after a rename the server confirmed. */
  edit(change: (items: readonly FileNode[]) => readonly FileNode[]): void {
    this.#set({ items: change(this.#listed.items) });
  }

  async #next(cursor: string): Promise<void> {
    const run = new AbortController();
    this.#run = run;
    const signal = AbortSignal.any([this.#signal, run.signal]);
    this.#set({ more: "loading" });
    try {
      const page = await listPage(
        this.#api,
        this.folder,
        this.#order,
        cursor,
        signal,
      );
      if (signal.aborted) return;
      // Free before the rows show: a list that is still short asks again at once.
      this.#run = this.#page = undefined;
      this.#cursor = page.next_cursor;
      this.#pages += 1;
      this.#set({
        items: joined(this.#listed.items, page.items),
        more: page.next_cursor === null ? undefined : "idle",
      });
    } catch (error) {
      if (signal.aborted) return;
      console.error(error);
      this.#run = this.#page = undefined;
      this.#set({ more: "failed" });
    }
  }

  #set(change: Partial<Listed>): void {
    this.#listed = { ...this.#listed, ...change };
    this.#onChange(this.#listed);
  }
}

const same = (a: Order, b: Order): boolean =>
  a.sort === b.sort && a.descending === b.descending;

/**
 * `items` without the `asked` ones, and `placed` where they stand now. A row that stands after
 * none of them is `unplaced`. Undefined when the server did not say where a row stands, or
 * said it of two rows because the folder changed between two answers.
 */
function merge(
  items: readonly FileNode[],
  asked: ReadonlySet<string>,
  placed: readonly PlacedNode[],
):
  | { items: readonly FileNode[]; unplaced: readonly string[] }
  | undefined {
  const after = new Map<string | null, FileNode>();
  for (const { previous, ...item } of placed) {
    if (previous === undefined || after.has(previous)) return undefined;
    after.set(previous, item);
  }
  const merged: FileNode[] = [];
  /** Adds the rows that stand, one after another, behind `id`. */
  const follow = (id: string | null): void => {
    for (let item = after.get(id); item; item = after.get(id)) {
      after.delete(id);
      merged.push(item);
      id = item.id;
    }
  };
  follow(null);
  for (const item of items) {
    if (asked.has(item.id)) continue;
    merged.push(item);
    follow(item.id);
  }
  return { items: merged, unplaced: [...after.values()].map(({ id }) => id) };
}

/** `items` and then `page`; a row that moved between the pages is only where it was last. */
function joined(
  items: readonly FileNode[],
  page: readonly FileNode[],
): readonly FileNode[] {
  const again = new Set(page.map((item) => item.id));
  return [...items.filter((item) => !again.has(item.id)), ...page];
}
