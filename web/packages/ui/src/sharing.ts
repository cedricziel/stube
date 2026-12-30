/**
 * The core's share routes a share panel needs (authorization `sharing`), through the window's
 * `ctx.api.fetch`: who may share, who has access, links, and the household's members.
 */
import type { ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

type Schemas = components["schemas"];

/** The object a share or a link is about, as the core describes it. */
export type SharedObject = Schemas["ObjectDto"];
/**
 * A share naming the caller, a group of theirs or their household (spec `sharing`). For a
 * household subject the audience `members` leaves guests out, and `everyone` includes them.
 */
export type Share = Schemas["ShareItem"];
/** A share link, new or listed; its token is never listed again after creation. */
export type ShareLink = Omit<Schemas["LinkItem"], "created_at">;
/** A share that names the caller, a group of theirs or their household. */
export type ReceivedShare = Share;
/** A member of the household. */
export type Member = Schemas["HouseholdMember"];

const client = (api: ApiAccess) => createApiClient<paths>(api);

/** Every page of a list; `next` asks for the one after `cursor`. */
async function listAll<T>(
  next: (paging: { limit: number; cursor?: string }) => Promise<{
    data: { items: T[]; next_cursor?: string | null };
  }>,
): Promise<T[]> {
  const items: T[] = [];
  for (let cursor: string | undefined; ;) {
    const { data } = await next({ limit: 200, ...(cursor ? { cursor } : {}) });
    items.push(...data.items);
    if (!data.next_cursor) return items;
    cursor = data.next_cursor;
  }
}

/** Which shares or links to list: about one object, about several (joined by commas), or one's own. */
interface About {
  readonly object?: string;
  readonly objects?: string;
}

const listShares = (
  api: ApiAccess,
  about: About & { readonly subject?: "me" },
  signal: AbortSignal,
): Promise<Share[]> =>
  listAll((paging) =>
    client(api).GET("/api/v1/shares", {
      params: { query: { ...about, ...paging } },
      signal,
    }),
  );

const listLinks = (
  api: ApiAccess,
  about: About & { readonly mine?: true },
  signal: AbortSignal,
): Promise<Schemas["LinkItem"][]> =>
  listAll((paging) =>
    client(api).GET("/api/v1/share-links", {
      params: { query: { ...about, ...paging } },
      signal,
    }),
  );

/** Whether the caller holds `permission` on `object` (authorization `POST /api/v1/authz/check`). */
export async function allowed(
  api: ApiAccess,
  permission: string,
  object: string,
  signal: AbortSignal,
): Promise<boolean> {
  const { data } = await client(api).POST("/api/v1/authz/check", {
    body: { permission, object },
    signal,
  });
  return data.allowed;
}

/** Every share that names the caller, a group of theirs or their household, whoever made it. */
export const sharesWithMe = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReceivedShare[]> => listShares(api, { subject: "me" }, signal);

/** An object's shares, needing `share` on it. */
export const objectShares = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<Share[]> => listShares(api, { object }, signal);

/** An object's live share links, needing `share` on it. */
export const objectLinks = (
  api: ApiAccess,
  object: string,
  signal: AbortSignal,
): Promise<ShareLink[]> => listLinks(api, { object }, signal);

/** The shares of at most 100 objects; those the caller may not share are left out. */
export const sharesOfObjects = (
  api: ApiAccess,
  objects: readonly string[],
  signal: AbortSignal,
): Promise<Share[]> => listShares(api, { objects: objects.join(",") }, signal);

/** The live links of at most 100 objects, with the same leave-out rule. */
export const linksOfObjects = (
  api: ApiAccess,
  objects: readonly string[],
  signal: AbortSignal,
): Promise<ShareLink[]> =>
  listLinks(api, { objects: objects.join(",") }, signal);

/** Creates a link; its `url` carries the token, which no later answer shows again. */
export async function createLink(
  api: ApiAccess,
  object: string,
  role: string,
  expiresAt: string,
  signal: AbortSignal,
  password?: string,
): Promise<Schemas["CreatedLink"]> {
  const { data } = await client(api).POST("/api/v1/share-links", {
    body: {
      object,
      role,
      expires_at: expiresAt,
      ...(password ? { password } : {}),
    },
    signal,
  });
  return data;
}

/** Removes a share or revokes a link. */
export async function unshare(
  api: ApiAccess,
  kind: "shares" | "share-links",
  id: string,
  signal: AbortSignal,
): Promise<void> {
  // Unlike a module's own paths, these take the global id; a bare UUID is answered with a 404.
  const which = { params: { path: { id } }, signal };
  await (kind === "shares"
    ? client(api).DELETE("/api/v1/shares/{id}", which)
    : client(api).DELETE("/api/v1/share-links/{id}", which));
}

/** The household's members; the list has no pages. */
export async function listMembers(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Member[]> {
  const { data } = await client(api).GET("/api/v1/household/members", {
    signal,
  });
  return data.items;
}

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
  await client(api).POST("/api/v1/shares", {
    body: {
      object,
      subject,
      role,
      ...(audience ? { audience } : {}),
      ...(expiresAt ? { expires_at: expiresAt } : {}),
    },
    signal,
  });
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
  const { data } = await client(api).PATCH("/api/v1/shares/{id}", {
    params: { path: { id }, header: { "If-Match": etag } },
    body: { role },
    signal,
  });
  return data;
}

/** Active links the caller created across objects, without any secrets. */
export const myLinks = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Schemas["LinkItem"][]> => listLinks(api, { mine: true }, signal);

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
