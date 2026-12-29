/**
 * A list read page by page: the first page shows at once and the next ones follow as it is
 * scrolled, one request at a time. A folder follows changes as well and has its own `Listing`.
 */
import type { More } from "./listing.ts";

export interface PageOf<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
}

/** The rows read so far; `more` is undefined once every row is there. */
export interface Rows<T> {
  readonly items: readonly T[];
  readonly more: More | undefined;
}

export class Pages<T extends { readonly id: string }> {
  readonly #read: (cursor: string | null) => Promise<PageOf<T>>;
  readonly #signal: AbortSignal;
  readonly #onChange: (rows: Rows<T>) => void;
  #rows: Rows<T> = { items: [], more: undefined };
  #cursor: string | null = null;

  /** `onChange` hears of the pages after the first, until `signal` ends. */
  constructor(
    read: (cursor: string | null) => Promise<PageOf<T>>,
    signal: AbortSignal,
    onChange: (rows: Rows<T>) => void,
  ) {
    this.#read = read;
    this.#signal = signal;
    this.#onChange = onChange;
  }

  async first(): Promise<Rows<T>> {
    this.#add(await this.#read(null));
    return this.#rows;
  }

  /** Reads the next page, unless one is on its way or nothing is left. */
  async more(): Promise<void> {
    if (this.#cursor === null || this.#rows.more === "loading") return;
    this.#rows = { ...this.#rows, more: "loading" };
    this.#onChange(this.#rows);
    try {
      const page = await this.#read(this.#cursor);
      if (this.#signal.aborted) return;
      this.#add(page);
    } catch (error) {
      if (this.#signal.aborted) return;
      console.error(error);
      this.#rows = { ...this.#rows, more: "failed" };
    }
    this.#onChange(this.#rows);
  }

  #add({ items, next_cursor }: PageOf<T>): void {
    // A row that moved between two pages is only where it was read last.
    const again = new Set(items.map(({ id }) => id));
    this.#cursor = next_cursor;
    this.#rows = {
      items: [...this.#rows.items.filter(({ id }) => !again.has(id)), ...items],
      more: next_cursor === null ? undefined : "idle",
    };
  }
}
