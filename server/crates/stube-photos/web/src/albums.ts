import { ProblemError, type ApiAccess, type SessionInfo } from "@stube/sdk";
import { localId, throwProblem } from "./timeline.ts";

/** One album as the list shows it, `GET /api/photos/v1/albums`. */
export interface AlbumSummary {
  /** The global album id, `stube:photos:album:<uuid>`. */
  readonly id: string;
  readonly title: string;
  readonly description: string;
  /** The photos in it that the caller holds and that are not in the trash. */
  readonly count: number;
  /** The global id of the cover asset, only while the caller holds it. */
  readonly cover: string | null;
  readonly role: string;
  readonly shared: boolean;
  readonly updated_at: string;
}

export interface AlbumPage {
  readonly items: readonly AlbumSummary[];
  /** The cursor of the next page; null on the last page. */
  readonly nextCursor: string | null;
}

/** What a member types into the New album dialog. */
export interface AlbumDraft {
  readonly title: string;
  readonly description: string;
}

export const MAX_TITLE = 200;
export const MAX_DESCRIPTION = 2000;

const BASE = "/api/photos/v1/albums";

/** The household roles that may use albums; the server decides, this only hides what would fail. */
const ALBUM_ROLES: ReadonlySet<string> = new Set(["owner", "admin", "member"]);

/** Whether the session may use albums: a user with a non-guest household role. */
export const canUseAlbums = (session: SessionInfo): boolean =>
  session.kind === "user" && ALBUM_ROLES.has(session.role);

/** One page of the caller's own albums, after `cursor` when there is one. */
export async function listAlbums(
  api: ApiAccess,
  cursor: string | null,
  signal: AbortSignal,
): Promise<AlbumPage> {
  const query = new URLSearchParams({ filter: "owned" });
  if (cursor) query.set("cursor", cursor);
  const response = await api.fetch(`${BASE}?${query.toString()}`, { signal });
  if (!response.ok) return throwProblem(response, "The albums could not be loaded");
  const body = (await response.json()) as {
    items: readonly AlbumSummary[];
    next_cursor: string | null;
  };
  return { items: body.items, nextCursor: body.next_cursor };
}

/**
 * The thumbnail of an album's cover. A summary carries no `thumb_v`, so the URL has no version and
 * the browser revalidates it by its ETag.
 */
export const coverUrl = (api: ApiAccess, cover: string): string =>
  api.mediaUrl(`/api/photos/v1/assets/${encodeURIComponent(localId(cover))}/thumbnail/thumb`);

/** The module-relative route of the Albums screen. */
export const ALBUMS_PATH = "/albums";

/** The album as `POST /albums` answers it. */
interface CreatedAlbum {
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly cover: string | null;
  readonly role: string;
  readonly updated_at: string;
}

/** What the server is sent for `draft`: trimmed, and no description when there is none. */
function bodyFor(draft: AlbumDraft): { title: string; description?: string } {
  const title = draft.title.trim();
  return draft.description === "" ? { title } : { title, description: draft.description };
}

/**
 * Creates an album. `key` is the `Idempotency-Key`: a retry of the same request carries the same
 * one, so a lost answer never makes a second album.
 */
export async function createAlbum(
  api: ApiAccess,
  draft: AlbumDraft,
  key: string,
  signal?: AbortSignal,
): Promise<AlbumSummary> {
  const response = await api.fetch(BASE, {
    method: "POST",
    headers: { "content-type": "application/json", "idempotency-key": `"${key}"` },
    body: JSON.stringify(bodyFor(draft)),
    ...(signal ? { signal } : {}),
  });
  if (!response.ok) return throwProblem(response, "The album could not be created");
  const album = (await response.json()) as CreatedAlbum;
  return {
    id: album.id,
    title: album.title,
    description: album.description,
    count: 0,
    cover: album.cover,
    role: album.role,
    shared: false,
    updated_at: album.updated_at,
  };
}

/** One `Idempotency-Key` per request body: the same body keeps its key, a changed one gets a new. */
export interface KeyHolder {
  keyFor(draft: AlbumDraft): string;
  reset(): void;
}

export function createKeyHolder(newKey: () => string = () => crypto.randomUUID()): KeyHolder {
  let held: { readonly body: string; readonly key: string } | null = null;
  return {
    keyFor(draft) {
      const body = JSON.stringify(bodyFor(draft));
      if (held?.body !== body) held = { body, key: newKey() };
      return held.key;
    },
    reset() {
      held = null;
    },
  };
}

/**
 * Whether a failed create may be sent again under the same key. The gateway stores and replays
 * every answer except a 5xx, so after a stored answer, a 4xx included, the same key only replays it.
 * Two 4xx answers are never stored and keep the key: a 429, which the rate limits give before the
 * idempotency layer is reached (`stube-gateway` `table.rs`), and the 409 `conflict` for a request
 * under this key that is still running (`idempotency/store.rs`, `begin`): a lost answer retried
 * early. A new key then would make a second album. No answer at all (a network error, a timeout, an
 * abort) keeps it too.
 */
export const retriesWithSameKey = (error: unknown): boolean =>
  !(error instanceof ProblemError) ||
  error.status >= 500 ||
  error.status === 429 ||
  (error.status === 409 && error.type === "urn:stube:problem:conflict");

export interface DraftErrors {
  title?: string | undefined;
  description?: string | undefined;
}

export type Validated =
  | { readonly ok: true; readonly value: AlbumDraft }
  | { readonly ok: false; readonly errors: DraftErrors };

/** The length in characters (code points), as the server counts it. */
const characters = (text: string): number => Array.from(text).length;

/** The draft as it would be sent, or what is wrong with it. */
export function validateDraft(draft: AlbumDraft): Validated {
  const title = draft.title.trim();
  const errors: DraftErrors = {};
  if (title === "") errors.title = "Enter a title";
  else if (characters(title) > MAX_TITLE)
    errors.title = `A title is at most ${String(MAX_TITLE)} characters`;
  if (characters(draft.description) > MAX_DESCRIPTION)
    errors.description = `A description is at most ${String(MAX_DESCRIPTION)} characters`;
  if (errors.title !== undefined || errors.description !== undefined) return { ok: false, errors };
  return { ok: true, value: { title, description: draft.description } };
}

/** A validation problem's errors by field; `other` holds the ones that name neither field. */
export function serverFieldErrors(problem: ProblemError): DraftErrors & { other?: string } {
  const found: DraftErrors & { other?: string } = {};
  for (const error of problem.errors) {
    if (error.pointer === "/title") found.title ??= error.detail;
    else if (error.pointer === "/description") found.description ??= error.detail;
    else found.other ??= error.detail;
  }
  return found;
}

/** "1 item" or "N items". */
export const countLabel = (count: number): string =>
  `${new Intl.NumberFormat("en").format(count)} ${count === 1 ? "item" : "items"}`;
