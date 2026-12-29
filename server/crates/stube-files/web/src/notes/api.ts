/** Notebook REST calls (notes-app D2 and D3). */
import type { ApiAccess } from "@stube/sdk";
import { newKey, pathId, post, send } from "../api.ts";

export interface Notebook {
  /** The folder's global id. */
  readonly id: string;
  readonly name: string;
  readonly own: boolean;
  readonly shared: boolean;
  readonly can_edit: boolean;
}

/** A note, or a folder inside a notebook. */
export interface Entry {
  readonly id: string;
  readonly parent: string;
  readonly kind: "folder" | "file";
  readonly name: string;
  readonly modified_at: string;
}

const BOOKS = "/api/files/v1/notebooks";

export async function listNotebooks(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Notebook[]> {
  const response = await send(api, BOOKS, { signal });
  return ((await response.json()) as { items: readonly Notebook[] }).items;
}

/** The person's first notebook: one that is there already, or the folder Notes in their Home. */
export async function firstNotebook(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Notebook> {
  return addNotebook(api, { name: "Notes", ensure: true }, newKey(), signal);
}

/** A new notebook in the person's Home, or a folder that is there as one. */
export async function addNotebook(
  api: ApiAccess,
  body:
    | { readonly name: string; readonly ensure?: true }
    | { readonly folder: string },
  key: string,
  signal: AbortSignal,
): Promise<Notebook> {
  const headers = { "Idempotency-Key": key };
  return (await (
    await post(api, BOOKS, body, signal, "POST", headers)
  ).json()) as Notebook;
}

/** The folder stays with everything in it; it only is no notebook any more. */
export async function removeNotebook(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
): Promise<void> {
  const headers = { "Idempotency-Key": newKey() };
  await send(api, `${BOOKS}/${pathId(book)}`, {
    method: "DELETE",
    headers,
    signal,
  });
}

/** Everything in a notebook, and the tag that says whether it is still the same. */
export async function listNotes(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
  /** Only the notes with a tag, or pictures in place of notes. */
  only: { readonly tag: string } | { readonly show: "pictures" } | object = {},
): Promise<{ entries: readonly Entry[]; etag: string | null }> {
  const entries: Entry[] = [];
  let etag: string | null = null;
  let cursor: string | null = "";
  while (cursor !== null) {
    const query = new URLSearchParams({
      ...only,
      ...(cursor && { cursor }),
    }).toString();
    const path = `${BOOKS}/${pathId(book)}/notes${query && `?${query}`}`;
    const response = await send(api, path, { signal });
    // The first page's: a change while the rest is read then shows on the next look.
    etag ??= response.headers.get("etag");
    const page = (await response.json()) as {
      items: readonly Entry[];
      next_cursor: string | null;
    };
    entries.push(...page.items);
    cursor = page.next_cursor;
  }
  return { entries, etag };
}

/** Whether the list still is what `etag` stood for. */
export async function unchanged(
  api: ApiAccess,
  book: string,
  etag: string,
  signal: AbortSignal,
): Promise<boolean> {
  const response = await api.fetch(`${BOOKS}/${pathId(book)}/notes?limit=1`, {
    headers: { "If-None-Match": etag },
    signal,
  });
  await response.body?.cancel();
  return response.status === 304;
}

export interface Linked {
  readonly linked_from: readonly {
    readonly id: string;
    readonly name: string;
  }[];
  /** There are more than the answer holds. */
  readonly truncated: boolean;
}

/** The notes that link to `note`, as far as the person may open them. */
export async function linkedFrom(
  api: ApiAccess,
  note: string,
  signal: AbortSignal,
): Promise<Linked> {
  const path = `/api/files/v1/files/${pathId(note)}/note-links`;
  return (await (await send(api, path, { signal })).json()) as Linked;
}

export interface Tag {
  /** Without `#`. */
  readonly tag: string;
  /** How many notes hold it. */
  readonly notes: number;
}

/** The tags of a notebook, the most used first. */
export async function listTags(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
): Promise<readonly Tag[]> {
  const response = await send(api, `${BOOKS}/${pathId(book)}/tags`, { signal });
  return ((await response.json()) as { items: readonly Tag[] }).items;
}

/** The notes of a notebook that hold `tag`. */
export async function listTagged(
  api: ApiAccess,
  book: string,
  tag: string,
  signal: AbortSignal,
): Promise<ReadonlySet<string>> {
  const { entries } = await listNotes(api, book, signal, { tag });
  return new Set(entries.map((entry) => entry.id));
}

export interface Renamed {
  /** The new name of the file. */
  readonly name: string;
  /** How many notes have the new name in their links. */
  readonly changed: number;
  /** How many notes keep a link to the old name. */
  readonly not_changed: number;
  /** Whether links were looked for: only when the person may open the whole notebook. */
  readonly links_checked: boolean;
  /** More notes link here than one rename can change. `not_changed` is their number. */
  readonly too_many_links: boolean;
}

/** Renames a note and the links to it, or only counts them. */
export async function renameNote(
  api: ApiAccess,
  note: string,
  body: {
    readonly name: string;
    readonly dry_run?: true;
    readonly change_links?: false;
  },
  key: string,
  signal: AbortSignal,
): Promise<Renamed> {
  const path = `/api/files/v1/files/${pathId(note)}/note-rename`;
  const headers = { "Idempotency-Key": key };
  return (await (
    await post(api, path, body, signal, "POST", headers)
  ).json()) as Renamed;
}
