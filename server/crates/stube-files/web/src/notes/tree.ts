/** A notebook's folders and notes, built from the flat list the server answers. */
import type { Entry } from "./api.ts";

const ORDER = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: "base",
});

/** A note's name as a person says it. */
export const titleOf = (name: string): string =>
  name.replace(/\.(?:md|markdown)$/i, "");

const fold = (text: string): string =>
  text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();

export interface Row {
  readonly entry: Entry;
  readonly title: string;
  /** From 1, as `aria-level` counts. */
  readonly level: number;
  /** The place among its siblings, from 1, and how many there are. */
  readonly place: number;
  readonly siblings: number;
  /** Unset for a note. */
  readonly open?: boolean;
}

export interface Found {
  readonly entry: Entry;
  readonly title: string;
  /** The folders it is in, such as `Trips / 2026`; empty at the top. */
  readonly where: string;
}

interface Known extends Found {
  readonly name: string;
  readonly path: string;
}

export class Tree {
  readonly #byId = new Map<string, Entry>();
  readonly #children = new Map<string, Entry[]>();
  readonly #book: string;
  #notes: readonly Known[] | undefined;

  constructor(book: string, entries: readonly Entry[]) {
    this.#book = book;
    for (const entry of entries) {
      this.#byId.set(entry.id, entry);
      const siblings = this.#children.get(entry.parent);
      if (siblings) siblings.push(entry);
      else this.#children.set(entry.parent, [entry]);
    }
    for (const siblings of this.#children.values())
      siblings.sort((a, b) =>
        a.kind === b.kind
          ? ORDER.compare(a.name, b.name)
          : a.kind === "folder"
            ? -1
            : 1,
      );
  }

  get(id: string): Entry | undefined {
    return this.#byId.get(id);
  }

  get empty(): boolean {
    return this.#byId.size === 0;
  }

  /** The folders above `id`, the nearest first, without the notebook itself. */
  above(id: string): readonly Entry[] {
    const found: Entry[] = [];
    let next = this.#byId.get(this.#byId.get(id)?.parent ?? "");
    while (next && !found.includes(next)) {
      found.push(next);
      next = this.#byId.get(next.parent);
    }
    return found;
  }

  /** The rows a person sees while the folders in `open` are open. */
  rows(open: ReadonlySet<string>): readonly Row[] {
    const rows: Row[] = [];
    const add = (parent: string, level: number): void => {
      const siblings = this.#children.get(parent) ?? [];
      for (const [at, entry] of siblings.entries()) {
        const folder = entry.kind === "folder";
        rows.push({
          entry,
          title: folder ? entry.name : titleOf(entry.name),
          level,
          place: at + 1,
          siblings: siblings.length,
          ...(folder && { open: open.has(entry.id) }),
        });
        if (folder && open.has(entry.id)) add(entry.id, level + 1);
      }
    };
    add(this.#book, 1);
    return rows;
  }

  /**
   * The notes that hold every word of `words` in their name or folders, the best first: names
   * that begin with them, then names with a word that does, then the rest. Without words, the
   * notes changed last.
   */
  find(words: string, limit = 50): readonly Found[] {
    this.#notes ??= [...this.#byId.values()]
      .filter((entry) => entry.kind === "file")
      .sort((a, b) => b.modified_at.localeCompare(a.modified_at))
      .map((entry) => {
        const title = titleOf(entry.name);
        const where = this.above(entry.id)
          .map((folder) => folder.name)
          .reverse()
          .join(" / ");
        const name = fold(title);
        return { entry, title, where, name, path: `${fold(where)} ${name}` };
      });
    const typed = fold(words).trim();
    if (!typed) return this.#notes.slice(0, limit);
    const parts = typed.split(/[\s/]+/).filter(Boolean);
    const rank = ({ name }: Known): number =>
      name === typed
        ? 0
        : name.startsWith(typed)
          ? 1
          : parts.every((part) => ` ${name}`.includes(` ${part}`))
            ? 2
            : parts.every((part) => name.includes(part))
              ? 3
              : 4;
    return this.#notes
      .filter(({ path }) => parts.every((part) => path.includes(part)))
      .map((note) => ({ note, rank: rank(note) }))
      .sort((a, b) => a.rank - b.rank)
      .slice(0, limit)
      .map(({ note }) => note);
  }
}
