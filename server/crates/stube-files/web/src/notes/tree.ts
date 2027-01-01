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

const keyOfFolder = (name: string): string =>
  name.normalize("NFC").toUpperCase().toLowerCase().normalize("NFC");

/** Names compared as the server compares them: without regard to case, and without the ending. */
export const keyOf = (name: string): string => keyOfFolder(titleOf(name));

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

export interface Offer extends Found {
  /** What to write between the brackets to mean this note. */
  readonly name: string;
}

/**
 * Names that a link cannot hold, or that the reader of a note would take apart: the signs of a
 * link, and what Markdown reads as code, emphasis or an address.
 */
export const UNWRITABLE =
  /[[\]|#\\`<>*~]|(?:^|[\s/])_|_(?:$|[\s/])|&#?\w+;|\S@\S|www\./i;

interface Known extends Found {
  readonly name: string;
  readonly path: string;
}

interface Keyed {
  readonly entry: Entry;
  /** The compared names of the folders above, the nearest first. */
  readonly above: readonly string[];
  readonly path: string;
}

export class Tree {
  readonly #byId = new Map<string, Entry>();
  readonly #children = new Map<string, Entry[]>();
  readonly #book: string;
  #notes: readonly Known[] | undefined;
  #byKey: Map<string, Keyed[]> | undefined;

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

  /** The folders `id` is in, as `Trips / 2026`; empty at the top. */
  where(id: string): string {
    return this.above(id)
      .map(({ name }) => name)
      .reverse()
      .join(" / ");
  }

  /** Every folder with its path, by path. The notebook itself is not among them. */
  get folders(): readonly { readonly id: string; readonly path: string }[] {
    const folders = [...this.#byId.values()].filter(
      (entry) => entry.kind === "folder",
    );
    return folders
      .map(({ id, name }) => {
        const above = this.where(id);
        return { id, path: above ? `${above} / ${name}` : name };
      })
      .sort((a, b) => ORDER.compare(a.path, b.path));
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

  /**
   * The note that `[[name]]` in a note of the folder `from` leads to (notes-app D4): the one in
   * the same folder, then the one with the shortest path, then the first by path.
   */
  resolve(name: string, from: string): Entry | undefined {
    const parts = name
      .split("/")
      .map((part) => part.trim())
      .filter(Boolean);
    const last = parts.pop();
    if (last === undefined) return undefined;
    this.#byKey ??= this.#keys();
    const folders = parts.map(keyOfFolder).reverse();
    return this.#byKey
      .get(keyOf(last))
      ?.filter(({ above }) =>
        folders.every((folder, at) => above[at] === folder),
      )
      .sort(
        (a, b) =>
          Number(b.entry.parent === from) - Number(a.entry.parent === from) ||
          a.above.length - b.above.length ||
          (a.path < b.path ? -1 : 1),
      )[0]?.entry;
  }

  /** What the relative address `path` in a note of the folder `from` leads to. */
  at(path: string, from: string): Entry | undefined {
    let place = from;
    let found: Entry | undefined;
    for (const part of path.split("/")) {
      if (part === "" || part === ".") continue;
      if (part === "..") {
        const above = this.#byId.get(place)?.parent;
        if (above === undefined) return undefined;
        place = above;
        found = undefined;
        continue;
      }
      const name = keyOfFolder(part);
      found = this.#children
        .get(place)
        ?.find((entry) => keyOfFolder(entry.name) === name);
      if (!found) return undefined;
      place = found.id;
    }
    return found?.kind === "file" ? found : undefined;
  }

  #keys(): Map<string, Keyed[]> {
    const keys = new Map<string, Keyed[]>();
    for (const entry of this.#byId.values()) {
      if (entry.kind !== "file") continue;
      const key = keyOf(entry.name);
      const above = this.above(entry.id).map((folder) =>
        folder.name.normalize("NFC"),
      );
      const path = [...above].reverse().concat(key).join("/");
      const one = { entry, above: above.map(keyOfFolder), path };
      const same = keys.get(key);
      if (same) same.push(one);
      else keys.set(key, [one]);
    }
    return keys;
  }

  /**
   * Where a note goes that a link names and that is not there yet, so that the link leads to it:
   * the folder of its path, or that path in the notebook when there is none.
   */
  placeFor(name: string): { folder: string; within?: string } {
    const parts = name
      .split("/")
      .map((part) => part.trim())
      .filter(Boolean)
      .slice(0, -1);
    if (!parts.length) return { folder: this.#book };
    const wanted = parts.map(keyOfFolder).reverse();
    for (const entry of this.#byId.values()) {
      if (entry.kind !== "folder") continue;
      const chain = [entry, ...this.above(entry.id)].map((folder) =>
        keyOfFolder(folder.name),
      );
      if (wanted.every((part, at) => chain[at] === part))
        return { folder: entry.id };
    }
    return { folder: this.#book, within: parts.join("/") };
  }

  /** What to write between the brackets in a note of the folder `from` to mean `entry`. */
  nameFor(entry: Entry, from: string): string {
    const title = titleOf(entry.name);
    const above = this.above(entry.id).map((folder) => folder.name);
    let name = title;
    for (
      let at = 0;
      this.resolve(name, from)?.id !== entry.id && at < above.length;
      at += 1
    )
      name = `${above
        .slice(0, at + 1)
        .reverse()
        .join("/")}/${title}`;
    return name;
  }

  /** Notes to offer in a note of the folder `from`, each by a name that leads to it. */
  offers(words: string, from: string, most = 6): readonly Offer[] {
    const offers: Offer[] = [];
    for (const { entry, title, where } of this.find(words)) {
      const name = this.nameFor(entry, from);
      if (UNWRITABLE.test(name) || this.resolve(name, from) !== entry) continue;
      offers.push({ entry, title, where, name });
      if (offers.length === most) break;
    }
    return offers;
  }

  /** The notes in `ids` as one list without folders, by name. */
  only(ids: ReadonlySet<string>): readonly Row[] {
    const notes = [...this.#byId.values()]
      .filter((entry) => entry.kind === "file" && ids.has(entry.id))
      .sort((a, b) => ORDER.compare(a.name, b.name));
    return notes.map((entry, at) => ({
      entry,
      title: titleOf(entry.name),
      level: 1,
      place: at + 1,
      siblings: notes.length,
    }));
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
        const where = this.where(entry.id);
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
