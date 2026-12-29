/**
 * The core's share routes a share panel needs (authorization `sharing`), through the window's
 * `ctx.api.fetch`: who may share, who has access, links, and the household's members.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";

/** The object a share or a link is about, as the core describes it (`ObjectDto`). */
export interface SharedObject {
  /** The object's global id, of any module. */
  readonly id: string;
  /** Its object type, such as `files/folder`. */
  readonly type: string;
  readonly title: string;
  readonly icon: string;
  readonly updated_at: string;
  /** The client route that opens it. */
  readonly deep_link: string;
}

/** A share naming the caller, a group of theirs or their household (spec `sharing`). */
export interface Share {
  readonly id: string;
  /** The version of the share; a server that lists none cannot change a share in place. */
  readonly etag?: string;
  /** The shared object; `object.id` is its global id. */
  readonly object: SharedObject;
  /** An account, group or household audience (authorization spec `sharing`). */
  readonly subject?: string;
  /** For a household subject: `members` leaves guests out, `everyone` includes them. */
  readonly audience?: "members" | "everyone";
  readonly role: string;
  readonly expires_at: string | null;
  readonly created_at: string;
  /** The sharer's account id; null for the system. */
  readonly created_by: string | null;
}

/** A share link as listed; the token is never listed again after creation. */
export interface ShareLink {
  readonly id: string;
  /** The object the link opens. */
  readonly object: SharedObject;
  readonly role: string;
  readonly expires_at: string | null;
  readonly has_password: boolean;
  readonly created_by: string | null;
}

/** A share that names the caller, a group of theirs or their household, as `GET /api/v1/shares?subject=me` lists it. */
export interface ReceivedShare {
  readonly id: string;
  /** The shared object, as the core describes it; `id` is its global id. */
  readonly object: { readonly id: string };
  /** An account, group or household audience. */
  readonly subject: string;
  readonly role: string;
}

/** A member of the household (identity `GET /api/v1/household/members`). */
export interface Member {
  readonly id: string;
  readonly display_name: string;
  readonly role: string;
}

interface Paged<T> {
  readonly items: readonly T[];
  readonly next_cursor: string | null;
}

async function send(
  api: ApiAccess,
  path: string,
  init: Omit<RequestInit, "headers"> & {
    readonly headers?: Readonly<Record<string, string>>;
  },
): Promise<Response> {
  const response = await api.fetch(path, {
    ...init,
    headers: { accept: "application/json", ...init.headers },
  });
  if (!response.ok)
    throw (
      (await ProblemError.fromResponse(response)) ??
      new ProblemError(
        {
          type: "about:blank",
          title: `The server answered ${String(response.status)}`,
        },
        response,
      )
    );
  return response;
}

const post = (
  api: ApiAccess,
  path: string,
  body: unknown,
  signal: AbortSignal,
): Promise<Response> =>
  send(api, path, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal,
  });

/** Every page of a list, 200 at a time. */
async function listAll<T>(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<T[]> {
  const join = path.includes("?") ? "&" : "?";
  const pageUrl = (cursor: string | null): string =>
    `${path}${join}limit=200${cursor === null ? "" : `&cursor=${encodeURIComponent(cursor)}`}`;
  const items: T[] = [];
  for (let cursor: string | null = null; ;) {
    const page = (await (
      await send(api, pageUrl(cursor), { signal })
    ).json()) as Paged<T>;
    items.push(...page.items);
    if (page.next_cursor === null) return items;
    cursor = page.next_cursor;
  }
}

/** Whether the caller holds `permission` on `object` (authorization `POST /api/v1/authz/check`). */
export async function allowed(
  api: ApiAccess,
  permission: string,
  object: string,
  signal: AbortSignal,
): Promise<boolean> {
  const response = await post(
    api,
    "/api/v1/authz/check",
    { permission, object },
    signal,
  );
  return ((await response.json()) as { allowed: boolean }).allowed;
}

/** Every share that names the caller, a group of theirs or their household, whoever made it. */
export const sharesWithMe = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReceivedShare[]> =>
  listAll<ReceivedShare>(api, "/api/v1/shares?subject=me", signal);

const about = <T>(
  api: ApiAccess,
  path: string,
  object: string,
  signal: AbortSignal,
): Promise<T[]> =>
  listAll<T>(api, `${path}?object=${encodeURIComponent(object)}`, signal);

/** An object's shares, needing `share` on it. */
export const objectShares = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<Share[]> => about<Share>(api, "/api/v1/shares", object, signal);

/** An object's live share links, needing `share` on it. */
export const objectLinks = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<ShareLink[]> =>
  about<ShareLink>(api, "/api/v1/share-links", object, signal);

const several = <T>(
  api: ApiAccess,
  path: string,
  objects: readonly string[],
  signal: AbortSignal,
): Promise<T[]> =>
  listAll<T>(
    api,
    `${path}?objects=${objects.map(encodeURIComponent).join(",")}`,
    signal,
  );

/** The shares of at most 100 objects; those the caller may not share are left out. */
export const sharesOfObjects = (
  api: ApiAccess,
  objects: readonly string[],
  signal: AbortSignal,
): Promise<Share[]> => several<Share>(api, "/api/v1/shares", objects, signal);

/** The live links of at most 100 objects, with the same leave-out rule. */
export const linksOfObjects = (
  api: ApiAccess,
  objects: readonly string[],
  signal: AbortSignal,
): Promise<ShareLink[]> =>
  several<ShareLink>(api, "/api/v1/share-links", objects, signal);

/** Creates a link; its `url` carries the token, which no later answer shows again. */
export async function createLink(
  api: ApiAccess,
  object: string,
  role: string,
  expiresAt: string,
  signal: AbortSignal,
): Promise<ShareLink & { readonly url: string }> {
  const response = await post(
    api,
    "/api/v1/share-links",
    { object, role, expires_at: expiresAt },
    signal,
  );
  return (await response.json()) as ShareLink & { url: string };
}

/** Removes a share (`/api/v1/shares/{id}`) or revokes a link (`/api/v1/share-links/{id}`). */
export async function unshare(
  api: ApiAccess,
  kind: "shares" | "share-links",
  id: string,
  signal: AbortSignal,
): Promise<void> {
  // Unlike a module's own paths, these take the global id; a bare UUID is answered with a 404.
  await send(api, `/api/v1/${kind}/${id}`, {
    method: "DELETE",
    signal,
  });
}

export const listMembers = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Member[]> =>
  listAll<Member>(api, "/api/v1/household/members", signal);

/**
 * Grants `role` on `object` to `subject`; a household subject names which of its people. A subject
 * that has a share already keeps it, with this role and this expiry: none makes it permanent.
 */
export async function share(
  api: ApiAccess,
  object: string,
  subject: string,
  role: string,
  signal: AbortSignal,
  audience?: "members" | "everyone",
  expiresAt?: string | null,
): Promise<void> {
  await post(
    api,
    "/api/v1/shares",
    {
      object,
      subject,
      role,
      ...(audience ? { audience } : {}),
      ...(expiresAt ? { expires_at: expiresAt } : {}),
    },
    signal,
  );
}

/**
 * Gives an existing share another role and returns it as it is then. It fails when the share is
 * gone (404) or was changed since `etag` was read (412), and never makes one.
 */
export async function changeShare(
  api: ApiAccess,
  id: string,
  etag: string,
  role: string,
  signal: AbortSignal,
): Promise<Share> {
  const response = await send(api, `/api/v1/shares/${id}`, {
    method: "PATCH",
    headers: { "content-type": "application/json", "if-match": etag },
    body: JSON.stringify({ role }),
    signal,
  });
  return (await response.json()) as Share;
}

/** Active links the caller created across objects, without any secrets. */
export const myLinks = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ShareLink[]> =>
  listAll<ShareLink>(api, "/api/v1/share-links?mine=true", signal);

/** What stays when one share goes. */
export interface AccessKept {
  /** The share that goes is the household's. */
  readonly household: boolean;
  /** The person still reaches it through the household's share. */
  readonly throughEveryone: boolean;
  /** The household's share gives them less than their own did. */
  readonly losesAdding: boolean;
  /** With the household's share gone, others still have their own. */
  readonly named: boolean;
}

/** What someone gets with a share, for the question before it. */
export interface AccessGained {
  /** The person's name, or the words for the whole household. */
  readonly who: string;
  /** Everyone in the household except guests, also who joins later. */
  readonly household: boolean;
  /** The person is a guest. An object for members only stays hidden from them for now. */
  readonly guest: boolean;
  /** The role they get. */
  readonly role: string;
  /** They have a weaker role already. */
  readonly raised: boolean;
}
