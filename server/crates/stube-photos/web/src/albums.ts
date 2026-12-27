import { ProblemError, type ApiAccess, type SessionInfo } from "@stube/sdk";
import { ALBUM_PATH, idUnder } from "./routes.ts";
import { localId, throwProblem, type TimelineAsset } from "./timeline.ts";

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
  /** The owner's account id, `stube:core:account:<uuid>`; their name is in the household's member list. */
  readonly owner?: string | null;
  readonly updated_at: string;
  /** Shared with the caller and never opened by them. */
  readonly never_opened?: boolean | null;
  /** How many items others added since the caller last saw the album, counted up to 100. */
  readonly new_count?: number | null;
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

/** One page of the caller's own albums, or of those shared with them, after `cursor` when there is one. */
export async function listAlbums(
  api: ApiAccess,
  cursor: string | null,
  signal: AbortSignal,
  filter: "owned" | "shared" = "owned",
  limit?: number,
): Promise<AlbumPage> {
  const query = new URLSearchParams({ filter });
  if (limit) query.set("limit", String(limit));
  if (cursor) query.set("cursor", cursor);
  const response = await api.fetch(`${BASE}?${query.toString()}`, { signal });
  if (!response.ok) return throwProblem(response, "The albums could not be loaded");
  const body = (await response.json()) as {
    items: readonly AlbumSummary[];
    next_cursor: string | null;
  };
  return { items: body.items, nextCursor: body.next_cursor };
}

/** Every album others let the member add to; it reads the shared list to its end to find them. */
export async function listContributable(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly AlbumSummary[]> {
  return (await listShared(api, signal)).filter(mayContribute);
}

/** The most albums the server gives at once. */
export const LIST_PAGE = 200;

/** Every album shared with the caller, over every page. */
export const listShared = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<readonly AlbumSummary[]> => listEvery(api, signal, "shared");

/** Every album of a list, over every page; `limit` is the page size. */
export async function listEvery(
  api: ApiAccess,
  signal: AbortSignal,
  filter: "owned" | "shared",
  limit?: number,
): Promise<readonly AlbumSummary[]> {
  // A page can repeat an album that moved across the cursor; it is listed once.
  const found = new Map<string, AlbumSummary>();
  let cursor: string | null = null;
  do {
    const page: AlbumPage = await listAlbums(api, cursor, signal, filter, limit);
    for (const album of page.items) found.set(album.id, album);
    cursor = page.nextCursor;
  } while (cursor);
  return [...found.values()];
}

/**
 * The thumbnail of an album's cover. A summary carries no `thumb_v`, so the URL has no version and
 * the browser revalidates it by its ETag.
 */
export const coverUrl = (api: ApiAccess, cover: string, variant: "thumb" | "preview" = "thumb"): string =>
  api.mediaUrl(`/api/photos/v1/assets/${encodeURIComponent(localId(cover))}/thumbnail/${variant}`);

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

/**
 * Whether a photo listing refused its cursor: the album's sort changed since the cursor was made, so
 * no cursor of the old listing can be used again. A 400 for any other field is not this.
 */
export const staleCursor = (error: unknown): boolean =>
  error instanceof ProblemError &&
  error.status === 400 &&
  error.errors.some((fault) => fault.pointer === "/cursor");

let ticks = 0;
/**
 * The next point on a clock that only counts. What happened before what, on this page, is told by
 * it and never by the wall clock, which two requests can share and a server's stamp can invert.
 */
export const stamp = (): number => (ticks += 1);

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

/** Whether the member may add to an album someone else shares with them. */
export const mayContribute = (album: { readonly role: string }): boolean =>
  album.role === "contributor";

/**
 * Whether an open album offers "Add photos": to a person who may add, and to its owner once the
 * server says who can see the album.
 */
export const offersAdding = (album: AlbumDetail): boolean =>
  mayContribute(album) || (album.role === "owner" && album.audience != null);

/**
 * What a person reads before they add photos to an album: who can see them now, for anyone but the
 * owner that the owner can widen that later, and that an original carries its location. People the
 * household's member list does not name are counted; the person themselves is left out.
 */
export function audienceNote(
  audience: AlbumAudience,
  { role, owner }: Pick<AlbumDetail, "role" | "owner">,
  names: ReadonlyMap<string, string>,
  me: string | null,
): string {
  const others = new Set([...(owner ? [owner] : []), ...audience.accounts]);
  if (me !== null) others.delete(me);
  const isOwner = role === "owner";
  if (isOwner && owner) others.delete(owner);
  if (isOwner && !audience.everyone && others.size === 0)
    return "Nobody else can see this album now.";
  const named = [...others].flatMap((id) => names.get(id) ?? []);
  const unnamed = others.size - named.length;
  if (unnamed > 0)
    named.push(
      `${String(unnamed)} ${named.length > 0 ? "other " : ""}${unnamed === 1 ? "person" : "people"}`,
    );
  const who = audience.everyone
    ? "Everyone in the household"
    : new Intl.ListFormat("en").format(named);
  const sharer = (owner ? names.get(owner) : undefined) ?? "The owner";
  const later = isOwner ? "" : `${sharer} can share the album with more people later. `;
  return `${who} can see what you add. ${later}Originals include where a photo was taken.`;
}

/** The line under one of the member's own albums. */
export const ownCaption = (album: AlbumSummary): string =>
  album.shared ? `${countLabel(album.count)} · Shared` : countLabel(album.count);

/** Who can view an album, as it tells a person who may add photos to it. */
export interface AlbumAudience {
  /** Everyone in the household can, guests aside, people who join later included. */
  readonly everyone: boolean;
  /** The account ids of the people who can, when it is not everyone. */
  readonly accounts: readonly string[];
}

/** One album as `GET /albums/{id}` answers it. It carries no count: the list's is the only one. */
export interface AlbumDetail {
  /** The global album id, `stube:photos:album:<uuid>`. */
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly cover: string | null;
  /** `taken_desc`, `taken_asc` or `added_desc`. */
  readonly sort: string;
  readonly revision: number;
  /** `owner`; of an album shared with the caller `viewer`, or `contributor` when they may add. */
  readonly role: string;
  /** The owner's account id; the album of someone who left has none. */
  readonly owner?: string | null;
  /** For the owner of a shared album: how many of its photos others do not see. */
  readonly not_shown_to_others?: number | null;
  /** For the owner and a person who may add; a server that lets only the owner add has none. */
  readonly audience?: AlbumAudience | null;
  readonly updated_at: string;
  /** When the server read this album: what `markSeen` says the caller has seen. */
  readonly read_at?: string | null;
}

/** One page of an album's photos, in the album's sort order. */
export interface AlbumAssetPage {
  readonly items: readonly TimelineAsset[];
  /** The cursor of the next page; null on the last page. */
  readonly nextCursor: string | null;
  /** On the first page only. */
  readonly totals: AlbumTotals | null;
}

/** The module-local REST path of an album, from its global id. */
const restPath = (id: string): string => `${BASE}/${encodeURIComponent(localId(id))}`;

/** One album; a 404 is a `ProblemError`, whatever the reason the album is not the caller's. */
export async function getAlbum(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
): Promise<AlbumDetail> {
  const response = await api.fetch(restPath(id), { signal });
  if (!response.ok) return throwProblem(response, "The album could not be loaded");
  return (await response.json()) as AlbumDetail;
}

/** Says the caller saw the album as it was at `through`; whether the server took it. */
export async function markSeen(api: ApiAccess, id: string, through: string, signal: AbortSignal): Promise<boolean> {
  const response = await api.fetch(`${restPath(id)}/seen`, {
    method: "POST",
    headers: { "content-type": "application/json", "idempotency-key": `"${crypto.randomUUID()}"` },
    body: JSON.stringify({ through }),
    signal,
  });
  return response.ok;
}

/** What an album's tile says about what the caller has not seen, or null. */
export const newLabel = (album: AlbumSummary): string | null => {
  if (album.never_opened) return "New";
  const count = album.new_count ?? 0;
  if (count < 1) return null;
  return `${count > 99 ? "99+" : String(count)} new`;
};

/** How many of the albums have something new: what a switch or a section says. */
export const countNew = (albums: readonly AlbumSummary[]): number =>
  albums.filter((album) => newLabel(album) !== null).length;

/** The fields an edit sends: only the ones the member changed, the title trimmed. */
export interface AlbumEdit {
  title?: string;
  description?: string;
  sort?: string;
  /** A photo's global id chooses the cover; `null` clears the choice. Left out, the cover stays. */
  cover?: string | null;
}

/** The orders an album's photos can be in, by the names the server knows them under. */
export const SORTS = [
  { value: "taken_desc", label: "Newest taken first" },
  { value: "taken_asc", label: "Oldest taken first" },
  { value: "added_desc", label: "Recently added first" },
] as const;

/** What a sort is called to a member; a sort this client does not know is shown as the server names it. */
export const sortLabel = (sort: string): string =>
  SORTS.find((known) => known.value === sort)?.label ?? sort;

/**
 * What saving `draft` over `album` sends. The same draft over the same album is the same bytes, so a
 * retry under the same `Idempotency-Key` is the same request; an empty edit sends nothing.
 */
export function editBody(
  album: Pick<AlbumDetail, "title" | "description"> & { readonly sort?: string },
  draft: AlbumDraft & { readonly sort?: string },
): AlbumEdit {
  const edit: AlbumEdit = {};
  const title = draft.title.trim();
  if (title !== album.title) edit.title = title;
  if (draft.description !== album.description) edit.description = draft.description;
  if (draft.sort !== undefined && draft.sort !== album.sort) edit.sort = draft.sort;
  return edit;
}

/**
 * What choosing `photo` as the cover sends: the cover alone, always. The cover an album shows is
 * the chosen photo, else the newest one, and the client cannot tell the two apart, so it never
 * decides that a choice changes nothing: the server does, and keeps the revision when it did not.
 * The cover is chosen by the photo's global id; `null` clears the choice and goes out as an
 * explicit `null`, while a key left out of an edit leaves the cover as it is.
 */
export const coverEdit = (photo: string | null): AlbumEdit => ({ cover: photo });

/** What the viewer says once the cover is chosen. */
export const COVER_SET_MESSAGE = "Album cover set.";

/**
 * What the viewer says when the album changed elsewhere before the choice arrived. The choice is
 * not sent again: the member decides once more, with the album as it is now.
 */
export const COVER_CONFLICT_MESSAGE = "The album was changed elsewhere. Choose the cover again.";

/** What a failed cover change means for the screen that asked. */
export type CoverFailure =
  /** The album moved on since it was read: read it again and decide. */
  | { readonly kind: "stale" }
  /** The album is gone or no longer the member's, or the server refused the photo: say so. */
  | { readonly kind: "failed"; readonly message: string };

export function coverFailure(error: unknown): CoverFailure {
  const failure = editFailure(error);
  switch (failure.kind) {
    case "stale":
      return { kind: "stale" };
    case "gone":
      return { kind: "failed", message: "This album isn't available any more" };
    case "fields":
      return { kind: "failed", message: "That photo can't be the album cover" };
    case "failed":
      return { kind: "failed", message: "The cover couldn't be set. Try again." };
  }
}

/**
 * Edits an album's title and description. `revision` is the one the member last read: it goes out as
 * `If-Match`, so an album that has moved on is refused with a 412 and never overwritten. `key` is the
 * `Idempotency-Key`: a retry of the same request carries the same one, so a lost answer never
 * records a second edit.
 */
export async function updateAlbum(
  api: ApiAccess,
  id: string,
  revision: number,
  edit: AlbumEdit,
  key: string,
  signal?: AbortSignal,
): Promise<AlbumDetail> {
  const response = await api.fetch(restPath(id), {
    method: "PATCH",
    headers: {
      "content-type": "application/json",
      "if-match": `"${String(revision)}"`,
      "idempotency-key": `"${key}"`,
    },
    body: JSON.stringify(edit),
    ...(signal ? { signal } : {}),
  });
  if (!response.ok) return throwProblem(response, "The album could not be saved");
  return (await response.json()) as AlbumDetail;
}

/** One `Idempotency-Key` per album, revision and edit: the same request keeps its key. */
export interface EditKeyHolder {
  keyFor(album: string, revision: number, edit: AlbumEdit): string;
  /** Forgets the held key whatever it is: a new opening is a request of its own. */
  reset(): void;
  /** Forgets `key` only if it is still the held one. */
  release(key: string): void;
}

export function createEditKeyHolder(
  newKey: () => string = () => crypto.randomUUID(),
): EditKeyHolder {
  let held: { readonly request: string; readonly key: string } | null = null;
  return {
    keyFor(album, revision, edit) {
      const request = JSON.stringify([album, revision, edit]);
      if (held?.request !== request) held = { request, key: newKey() };
      return held.key;
    },
    reset() {
      held = null;
    },
    release(key) {
      if (held?.key === key) held = null;
    },
  };
}

/** What a failed edit means for the dialog. */
export type EditFailure =
  /** The album moved on since it was read: keep the draft, read it again, ask for a second look. */
  | { readonly kind: "stale" }
  /** The album is gone or no longer the member's. */
  | { readonly kind: "gone" }
  /** The server refused a field. */
  | { readonly kind: "fields"; readonly errors: DraftErrors & { other?: string } }
  /** Anything else; `retry` when the same request may pass. */
  | { readonly kind: "failed"; readonly message: string; readonly retry: boolean };

export function editFailure(error: unknown): EditFailure {
  if (!(error instanceof ProblemError) || retriesWithSameKey(error))
    return { kind: "failed", message: "The album couldn't be saved. Try again.", retry: true };
  if (error.status === 412) return { kind: "stale" };
  if (error.status === 404 || error.status === 403) return { kind: "gone" };
  if (error.status === 400) {
    const errors = serverFieldErrors(error);
    if (
      errors.title !== undefined ||
      errors.description !== undefined ||
      errors.other !== undefined
    )
      return { kind: "fields", errors };
  }
  return { kind: "failed", message: error.title, retry: false };
}

/**
 * One page of an album's photos, after `cursor` when there is one. It never asks for hidden photos:
 * the server leaves the caller's own hidden photos and a still's paired clip out, and so does this.
 */
export async function listAlbumAssets(
  api: ApiAccess,
  id: string,
  cursor: string | null,
  signal: AbortSignal,
  newSince?: string,
): Promise<AlbumAssetPage> {
  const query = new URLSearchParams();
  // A later page's cursor carries the time it counts from.
  if (cursor) query.set("cursor", cursor);
  else if (newSince !== undefined) query.set("new_since", newSince);
  const suffix = query.size > 0 ? `?${query.toString()}` : "";
  const response = await api.fetch(`${restPath(id)}/assets${suffix}`, { signal });
  if (!response.ok) return throwProblem(response, "The photos could not be loaded");
  const body = (await response.json()) as {
    items?: readonly TimelineAsset[] | null;
    next_cursor?: string | null;
    totals?: AlbumTotals;
  } | null;
  // A page that is no list of photos is a failure like any other, never something for the screen.
  if (!Array.isArray(body?.items)) {
    throw new ProblemError(
      { type: "about:blank", title: "The photos could not be loaded", status: response.status },
      response,
    );
  }
  return { items: body.items, nextCursor: body.next_cursor ?? null, totals: body.totals ?? null };
}

/** What one visit of an album counts as new from; its first read fixes it. */
export interface Visit {
  read: boolean;
  /** The member had not opened the album before: it is new as a whole, so no photo is marked. */
  neverOpened: boolean;
  since: string | undefined;
}

export const newVisit = (): Visit => ({ read: false, neverOpened: false, since: undefined });

/** The first page of an album as `visit` sees it. */
export async function listFirstAssets(
  api: ApiAccess,
  id: string,
  visit: Visit,
  signal: AbortSignal,
): Promise<AlbumAssetPage> {
  let page: AlbumAssetPage;
  try {
    page = await listAlbumAssets(api, id, null, signal, visit.since);
  } catch (error) {
    const refused =
      visit.since !== undefined &&
      error instanceof ProblemError &&
      error.errors.some((field) => field.pointer === "/new_since");
    if (!refused) throw error;
    visit.since = undefined;
    page = await listAlbumAssets(api, id, null, signal);
  }
  if (!visit.read) {
    visit.read = true;
    visit.neverOpened = page.totals?.never_opened === true;
  }
  visit.since ??= page.totals?.new_since;
  return { ...page, totals: page.totals && { ...page.totals, never_opened: visit.neverOpened } };
}

/** What `POST /albums/{id}/assets` answers. */
export interface AddResult {
  readonly added: readonly string[];
  readonly skipped: readonly { readonly id: string; readonly reason: string }[];
}

/**
 * The photos of one add, each once and in a fixed order. The gateway hashes the raw body against the
 * `Idempotency-Key`, so the key and the bytes sent must come from the same set the same way.
 */
export function canonicalAssetIds(ids: readonly string[]): string[] {
  return [...new Set(ids)].sort();
}

/**
 * Adds photos to an album. `key` is the `Idempotency-Key`: a retry of the same request carries the
 * same one, so a lost answer never records a second add.
 */
export async function addToAlbum(
  api: ApiAccess,
  id: string,
  assetIds: readonly string[],
  key: string,
  signal?: AbortSignal,
): Promise<AddResult> {
  const response = await api.fetch(`${restPath(id)}/assets`, {
    method: "POST",
    headers: { "content-type": "application/json", "idempotency-key": `"${key}"` },
    body: JSON.stringify({ assets: canonicalAssetIds(assetIds) }),
    ...(signal ? { signal } : {}),
  });
  if (!response.ok) return throwProblem(response, "The photos could not be added");
  return (await response.json()) as AddResult;
}

/** One `Idempotency-Key` per album and photo set: the same set keeps its key, a changed one gets a new. */
export interface AddKeyHolder {
  keyFor(album: string, assetIds: readonly string[]): string;
  /** Forgets the held key whatever it is: a new opening is a request of its own. */
  reset(): void;
  /** Forgets `key` only if it is still the held one; a request that ended may not wipe a later one's. */
  release(key: string): void;
}

export function createAddKeyHolder(newKey: () => string = () => crypto.randomUUID()): AddKeyHolder {
  let held: { readonly request: string; readonly key: string } | null = null;
  return {
    keyFor(album, assetIds) {
      const request = JSON.stringify([album, canonicalAssetIds(assetIds)]);
      if (held?.request !== request) held = { request, key: newKey() };
      return held.key;
    },
    reset() {
      held = null;
    },
    release(key) {
      if (held?.key === key) held = null;
    },
  };
}

/** What `POST /albums/{id}/assets/remove` answers: the one reason a photo is skipped is `not-found`. */
export interface RemoveResult {
  readonly removed: readonly string[];
  readonly skipped: readonly { readonly id: string; readonly reason: string }[];
}

/**
 * Takes photos out of an album; they stay in the library. `key` is the `Idempotency-Key`: a retry of
 * the same request carries the same one and the same bytes, so a lost answer never records a second
 * removal.
 */
export async function removeFromAlbum(
  api: ApiAccess,
  id: string,
  assetIds: readonly string[],
  key: string,
  signal?: AbortSignal,
): Promise<RemoveResult> {
  const response = await api.fetch(`${restPath(id)}/assets/remove`, {
    method: "POST",
    headers: { "content-type": "application/json", "idempotency-key": `"${key}"` },
    body: JSON.stringify({ assets: canonicalAssetIds(assetIds) }),
    ...(signal ? { signal } : {}),
  });
  if (!response.ok) return throwProblem(response, "The photos could not be removed");
  return (await response.json()) as RemoveResult;
}

/** One key per album and photo set, as for an add: the same set keeps its key, a changed one gets a new. */
export const createRemoveKeyHolder = createAddKeyHolder;

/** What the viewer says once a photo is out of the album; the photo itself is not deleted. */
export const REMOVED_MESSAGE = "Removed from this album. It's still in your library.";

/** What the owner is told of a photo that is in someone else's library. */
export const REMOVED_OF_OTHERS_MESSAGE =
  "Removed from this album. It's still in the library of the person who added it.";

/** What the viewer says when the server did not find the photo in the album. */
export const NOT_IN_ALBUM_MESSAGE = "That photo isn't in this album any more.";

/** What removing one photo came to, for the screen that asked. */
export type RemoveAnswer =
  | { readonly kind: "removed" | "gone"; readonly message: string }
  | { readonly kind: "failed"; readonly message: string };

/**
 * What the answer to a removal of the single photo `id` is. The photo is `removed` or it was
 * `skipped`, which is `gone`: it was not in the album for the caller. Any other answer is not one
 * this client can tell more about, and is a failure that may be tried again.
 */
export function removeAnswer(result: RemoveResult, id: string, own = true): RemoveAnswer {
  if (result.removed.includes(id))
    return { kind: "removed", message: own ? REMOVED_MESSAGE : REMOVED_OF_OTHERS_MESSAGE };
  if (result.skipped.some((skipped) => skipped.id === id))
    return { kind: "gone", message: NOT_IN_ALBUM_MESSAGE };
  return { kind: "failed", message: "The photo couldn't be removed from the album" };
}

/**
 * What removing a selection did, in a sentence, built only from the server's own answer: the photos
 * it removed and the ones it did not find in the album (its only reason to skip). `notSent` counts
 * the selected photos that were left out of the request because a removal of them was already
 * pending; they are said as such and not counted as either. `own` is whether all of them are in
 * the member's library.
 */
export function removeSummary(result: RemoveResult, notSent = 0, own = true): string {
  const removed = result.removed.length;
  const missing = result.skipped.length;
  const photos = (count: number): string => `${String(count)} ${count === 1 ? "photo" : "photos"}`;
  const parts: string[] = [];
  if (removed > 0) parts.push(`Removed ${photos(removed)} from this album.`);
  if (missing > 0)
    parts.push(`${photos(missing)} ${missing === 1 ? "was" : "were"} no longer in it.`);
  if (notSent > 0)
    parts.push(
      `${photos(notSent)} already being removed ${notSent === 1 ? "was" : "were"} left out.`,
    );
  if (removed > 0)
    parts.push(
      own
        ? removed === 1
          ? "It's still in your library."
          : "They're still in your library."
        : "Whoever added a photo still has it.",
    );
  return parts.length > 0 ? parts.join(" ") : "No photos were removed from this album.";
}

/** What a failed removal of a selection says: the server's own title when it gave one. */
export function bulkRemoveFailure(error: unknown): string {
  if (error instanceof ProblemError && error.status !== 404 && error.status !== 403) {
    const title = error.title.trim();
    if (error.type !== "about:blank" && title !== "") return title;
  }
  return removeFailure(error).message;
}

/** What a failed removal says; a missing or forbidden album is gone for the member alike. */
export function removeFailure(error: unknown): Extract<RemoveAnswer, { kind: "failed" }> {
  if (error instanceof ProblemError && (error.status === 404 || error.status === 403))
    return { kind: "failed", message: "This album isn't available any more" };
  return { kind: "failed", message: "The photo couldn't be removed from the album" };
}

const photos = (count: number): string => `${String(count)} ${count === 1 ? "photo" : "photos"}`;

/**
 * What an add did, in a sentence. A photo that was not found and one the member does not hold are
 * worded alike, so the sentence never tells more than the server's answer allows; a photo the album
 * already held is told apart.
 */
export function addSummary(result: AddResult): string {
  const already = result.skipped.filter((skipped) => skipped.reason === "already-present").length;
  const failed = result.skipped.length - already;
  const parts: string[] = [];
  if (result.added.length > 0) parts.push(`Added ${photos(result.added.length)}.`);
  if (already > 0)
    parts.push(`${photos(already)} ${already === 1 ? "was" : "were"} already in the album.`);
  if (failed > 0) parts.push(`${photos(failed)} couldn't be added.`);
  return parts.length > 0 ? parts.join(" ") : "No photos were added.";
}

/** The module-relative path of one album: its whole global id as ONE encoded path segment. */
export const albumPath = (id: string): string => `${ALBUMS_PATH}/${encodeURIComponent(id)}`;

const ALBUM_ID =
  /^stube:photos:album:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export type AlbumRoute =
  | { readonly kind: "list" }
  | { readonly kind: "detail"; readonly id: string }
  | { readonly kind: "unavailable" };

/**
 * What a module-relative path asks of the Albums section: `null` when it is not under `/albums` or
 * `/album` (the canonical module-qualified route), the list for `/albums`, an album for exactly one
 * segment that decodes (once) to a global album id, and "unavailable" for any other segment, an
 * extra one, an encoded slash or a malformed escape, and for `/album` alone. It never throws.
 */
export function parseAlbumRoute(path: string): AlbumRoute | null {
  const canonical = idUnder(path, ALBUM_PATH, ALBUM_ID);
  if (canonical !== null) return canonical === undefined ? { kind: "unavailable" } : { kind: "detail", id: canonical };
  if (path !== ALBUMS_PATH && !path.startsWith(`${ALBUMS_PATH}/`)) return null;
  const rest = path.slice(ALBUMS_PATH.length + 1);
  if (rest === "" || rest === "/") return { kind: "list" };
  const id = idUnder(path, ALBUMS_PATH, ALBUM_ID);
  return id === undefined || id === null ? { kind: "unavailable" } : { kind: "detail", id };
}

/** What adding to the chosen album came to; the album picker shows `message` and stays open. */
export type PickerOutcome =
  | {
      readonly ok: true;
      /** What the add came to, handed to the caller once the picker has closed. */
      readonly message?: string;
    }
  | {
      readonly ok: false;
      readonly message: string;
      /** The same add can be tried again, and the button says so. */
      readonly retry?: boolean;
      /** The albums are read again, as the chosen one is gone. */
      readonly refresh?: boolean;
    };

/** The most photos one add takes; the selection holds no more than this. */
export const ADD_LIMIT = 500;

/** Why a set of this many photos cannot be added, or null when it can. */
export const addBlock = (count: number): string | null =>
  count > ADD_LIMIT ? `Choose up to ${String(ADD_LIMIT)} photos at a time` : null;

/**
 * What a failed add means for the picker. A missing album and one the member may only look at now
 * are worded alike; a full one is full; a request the server refused as invalid shows its own title. Anything
 * that may pass (no answer, a 5xx, a 429, a request still running under the same key) is offered
 * again.
 */
export function addOutcome(error: unknown): Extract<PickerOutcome, { ok: false }> {
  if (!(error instanceof ProblemError) || retriesWithSameKey(error))
    return { ok: false, message: "The photos couldn't be added", retry: true };
  if (error.status === 404 || error.status === 403)
    return { ok: false, message: "You can't add to that album any more", refresh: true };
  if (error.status === 409 && error.type === "urn:stube:problem:photos:album-limit")
    return { ok: false, message: "That album is full" };
  return { ok: false, message: error.title };
}

/** The problem a failed read of the albums shows: a failure without a problem of its own is an internal one. */
export function readProblem(error: unknown, title: string): ProblemError {
  if (error instanceof ProblemError && error.type !== "about:blank") return error;
  const failure = error instanceof ProblemError ? error : null;
  return new ProblemError(
    {
      type: "urn:stube:problem:internal",
      title: failure?.title ?? title,
      status: failure?.status ?? 500,
      detail: failure?.detail,
    },
    new Response(null, { status: failure?.status ?? 500 }),
  );
}

/** What the screens call the lists the switch chooses between. */
export const MY_ALBUMS = "My albums";
export const SHARED_WITH_ME = "Shared with me";

/** The line under a shared album's title, or its count alone while the owner's name is not known. */
export const sharedCaption = (album: AlbumSummary, names: ReadonlyMap<string, string>): string => {
  const name = album.owner ? names.get(album.owner) : undefined;
  return name ? `Shared by ${name} · ${countLabel(album.count)}` : countLabel(album.count);
};

/** Why others may not see every photo of an album. */
const NOT_SHOWN_WHY = "They only see photos you can edit and have not hidden.";

/**
 * What the share screen says of the photos others do not see, in the words of the Photos app.
 * Nothing while the server sends no count: that is so before the first share, and the album read
 * cannot tell it from a library too large to count.
 */
export function notShownLabel(count: number | null | undefined): string | null {
  if (count === null || count === undefined) return null;
  if (count < 1) return "Others see every photo in this album.";
  if (count === 1) return `1 photo is not shown to others. ${NOT_SHOWN_WHY}`;
  const n = new Intl.NumberFormat("en").format(count);
  return `${n} photos are not shown to others. ${NOT_SHOWN_WHY}`;
}

/** The roles an album is shared as where the server offers no other: looking only. */
export const LOOKING: Readonly<Record<string, string>> = { viewer: "Can view" };
/** The roles of an album people may be let add to; each gives more than the one before it. */
export const LOOKING_AND_ADDING: Readonly<Record<string, string>> = {
  ...LOOKING,
  contributor: "Can view and add",
};

/** What all pages of an album hold together, as the server says it on the first one. */
export interface AlbumTotals {
  readonly photos: number;
  readonly videos: number;
  readonly first_taken?: string;
  readonly last_taken?: string;
  /** How many photos are new to the member, counted up to 100. */
  readonly new?: number;
  readonly never_opened?: boolean;
  /** The time `new` counts from, to be sent back as it came. */
  readonly new_since?: string;
}

/** Keeps a number with its word and the date range together: a line breaks after "·" or ",". */
const NBSP = "\u00a0";

/** "Jul 12 – 14, 2026 · 2 photos, 1 video"; nothing for an empty album or one not known. */
export function totalsLine(totals: AlbumTotals | null, locale: string): string {
  if (!totals) return "";
  const { photos, videos } = totals;
  const [first, last] = [totals.first_taken, totals.last_taken].map((taken) =>
    Date.parse(`${taken?.slice(0, 10) ?? ""}T00:00:00Z`),
  );
  const dates =
    first === undefined || last === undefined || !Number.isFinite(first) || !Number.isFinite(last)
      ? ""
      : new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeZone: "UTC" })
          .formatRange(first, last)
          // The dash keeps its thin spaces, and a line may not break after it either.
          .replace(/–/g, "–\u2060")
          .replace(/\u2009/g, "\u202f")
          .replace(/ /g, NBSP);
  const counted = (count: number, one: string): string =>
    `${count.toLocaleString(locale)}${NBSP}${one}${count === 1 ? "" : "s"}`;
  const counts = [
    ...(photos > 0 ? [counted(photos, "photo")] : []),
    ...(videos > 0 ? [counted(videos, "video")] : []),
  ].join(", ");
  return dates && counts ? `${dates}${NBSP}· ${counts}` : counts;
}

/** `contents` followed by what of the album is new to the member. */
export function withNews(contents: string, totals: AlbumTotals | null): string {
  const count = totals?.new ?? 0;
  const news = totals?.never_opened
    ? "New"
    : count > 0
      ? `${count > 99 ? "99+" : String(count)}${NBSP}new`
      : "";
  return [contents, news].filter(Boolean).join(`${NBSP}· `);
}

/** [`totalsLine`] of a whole album's items. */
export function contentsLine(items: readonly Pick<TimelineAsset, "kind" | "taken_local">[], locale: string): string {
  // The day leads `taken_local` at a fixed width, so the text orders by day.
  const days = items.map((item) => item.taken_local.slice(0, 10)).filter((day) => !Number.isNaN(Date.parse(day)));
  const videos = items.filter((item) => item.kind === "video").length;
  const totals: AlbumTotals = {
    photos: items.length - videos,
    videos,
    ...(days.length > 0 && {
      first_taken: days.reduce((first, day) => (day < first ? day : first)),
      last_taken: days.reduce((last, day) => (day > last ? day : last)),
    }),
  };
  return totalsLine(totals, locale);
}
