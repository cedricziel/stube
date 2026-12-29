/** Notebook REST calls (notes-app D2 and D3). */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { newKey, pathId, post } from "../api.ts";
import { clientOf, type Schemas } from "../client.ts";

/** A folder of notes, by its global ID. */
export type Notebook = Schemas["Notebook"];

/** A note, or a folder inside a notebook. */
export type Entry = Omit<Schemas["NotebookEntry"], "kind"> & {
  readonly kind: "folder" | "file";
};

export async function listNotebooks(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly Notebook[]> {
  const { data } = await clientOf(api).GET("/api/files/v1/notebooks", { signal });
  return data.items;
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
  const params = { header: { "Idempotency-Key": key } };
  const { data } = await clientOf(api).POST("/api/files/v1/notebooks", { params, body, signal });
  return data;
}

/** The folder stays with everything in it; it only is no notebook any more. */
export async function removeNotebook(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
): Promise<void> {
  await clientOf(api).DELETE("/api/files/v1/notebooks/{id}", {
    params: { path: { id: pathId(book) }, header: { "Idempotency-Key": newKey() } },
    signal,
  });
}

/** Everything in a notebook, and the tag that says whether it is still the same. */
export async function listNotes(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
  /** Only the notes with a tag, or pictures in place of notes. */
  only: { readonly tag?: string; readonly show?: "pictures" } = {},
): Promise<{ entries: readonly Entry[]; etag: string | null }> {
  const entries: Entry[] = [];
  let etag: string | null = null;
  let cursor = "" as string | null;
  while (cursor !== null) {
    const { data, response } = await clientOf(api).GET("/api/files/v1/notebooks/{id}/notes", {
      params: { path: { id: pathId(book) }, query: { ...only, ...(cursor && { cursor }) } },
      signal,
    });
    // The first page's: a change while the rest is read then shows on the next look.
    etag ??= response.headers.get("etag");
    entries.push(...(data.items as readonly Entry[]));
    cursor = data.next_cursor ?? null;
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
  try {
    await clientOf(api).GET("/api/files/v1/notebooks/{id}/notes", {
      params: { path: { id: pathId(book) }, query: { limit: 1 } },
      init: { headers: { "If-None-Match": etag } },
      signal,
    });
  } catch (error) {
    // The client throws every answer that is no success, so 304 as well.
    if (error instanceof ProblemError) return error.status === 304;
    throw error;
  }
  return false;
}

export type Linked = Schemas["NoteLinks"];

/** The notes that link to `note`, as far as the person may open them. */
export async function linkedFrom(
  api: ApiAccess,
  note: string,
  signal: AbortSignal,
): Promise<Linked> {
  const { data } = await clientOf(api).GET("/api/files/v1/files/{id}/note-links", {
    params: { path: { id: pathId(note) } },
    signal,
  });
  return data;
}

/** A tag without its `#`, and how many notes hold it. */
export type Tag = Schemas["NoteTag"];

/** The tags of a notebook, the most used first. */
export async function listTags(
  api: ApiAccess,
  book: string,
  signal: AbortSignal,
): Promise<readonly Tag[]> {
  const { data } = await clientOf(api).GET("/api/files/v1/notebooks/{id}/tags", {
    params: { path: { id: pathId(book) } },
    signal,
  });
  return data.items;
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
