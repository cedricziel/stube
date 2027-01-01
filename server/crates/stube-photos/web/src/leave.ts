import type { ApiAccess } from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
import { clientOf } from "./client.ts";
import { listAlbumAssets } from "./albums.ts";
import { said } from "./texts/index.ts";
import { sharesWithMe, unshare, type ReceivedShare } from "@stube/ui";

const ACCOUNT = "stube:core:account:";
const HOUSEHOLD = "stube:core:household:";

/**
 * How an album reaches the member: through shares that name their account, which they can end, and
 * through the household's share, which they can leave.
 */
export interface Reach {
  /** The ids of the shares that name the member's account. */
  readonly own: readonly string[];
  /** The ids of the household shares that reach the member. */
  readonly household: readonly string[];
}

/** Tells the shares of `album` that name the member's account from the household's. */
export function reachOf(
  shares: readonly ReceivedShare[],
  album: string,
): Reach {
  const own: string[] = [];
  const household: string[] = [];
  for (const share of shares) {
    if (share.object.id !== album) continue;
    if (share.subject.startsWith(ACCOUNT)) own.push(share.id);
    else if (share.subject.startsWith(HOUSEHOLD)) household.push(share.id);
  }
  return { own, household };
}

/** How the member reaches `album`; it needs no right on the album beyond seeing it. */
export async function reach(
  api: ApiAccess,
  album: string,
  signal: AbortSignal,
): Promise<Reach> {
  return reachOf(await sharesWithMe(api, signal), album);
}

/** Leaves the household's share. The route takes the share's global id. */
async function leaveShare(
  api: ApiAccess,
  id: string,
  signal: AbortSignal,
  failure: string,
): Promise<void> {
  try {
    await clientOf(api).POST("/api/v1/shares/{id}/leave", {
      params: { path: { id } },
      signal,
      failure: said(failure),
    });
  } catch (error) {
    if (!(error instanceof ProblemError) || error.status !== 404) throw error;
  }
}

/**
 * Leaves the household's share first, then ends the member's own: a failure in between is repaired
 * by leaving again. A share that is gone already counts as ended.
 */
export async function leave(
  api: ApiAccess,
  how: Reach,
  signal: AbortSignal,
  failure = "Could not leave the album.",
): Promise<void> {
  for (const id of how.household) await leaveShare(api, id, signal, failure);
  for (const id of how.own) {
    try {
      await unshare(api, "shares", id, signal);
    } catch (error) {
      if (!(error instanceof ProblemError) || error.status !== 404) throw error;
    }
  }
}

/** The pages of an album read to count the member's photos; past them the count is not given. */
const COUNTED_PAGES = 20;

/**
 * How many photos of an album the member added, or `"some"` when it is too long to count or could
 * not be read. A server that does not say who added a photo has let nobody but the owner add.
 */
export async function countAdded(
  api: ApiAccess,
  album: string,
  me: string | null,
  signal: AbortSignal,
): Promise<number | "some"> {
  let count = 0;
  let cursor: string | null = null;
  try {
    for (let read = 0; read < COUNTED_PAGES; read += 1) {
      const page = await listAlbumAssets(api, album, cursor, signal);
      if (page.items.every((item) => item.added_by === undefined)) return count;
      count += page.items.filter((item) => item.added_by === me).length;
      cursor = page.nextCursor;
      if (cursor === null) return count;
    }
  } catch {
    // Leaving does not depend on the number.
  }
  return "some";
}
