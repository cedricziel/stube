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
): Promise<{ entries: readonly Entry[]; etag: string | null }> {
  const entries: Entry[] = [];
  let etag: string | null = null;
  let cursor: string | null = "";
  while (cursor !== null) {
    const query: string = cursor && `?cursor=${encodeURIComponent(cursor)}`;
    const response = await send(api, `${BOOKS}/${pathId(book)}/notes${query}`, {
      signal,
    });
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
