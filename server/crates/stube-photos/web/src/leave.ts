import type { ApiAccess } from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
import { listAlbumAssets } from "./albums.ts";
import { sharesWithMe, unshare, type ReceivedShare } from "@stube/ui";

const ACCOUNT = "stube:core:account:";

/**
 * How an album reaches the member: through shares that name their account, which they can end, and
 * through others (the household, a group), which they cannot.
 */
export interface Reach {
  /** The ids of the shares that name the member's account. */
  readonly own: readonly string[];
  /** Whether a share with the household or a group reaches the member too. */
  readonly others: boolean;
}

/** Tells the shares of `album` that name the member's account from the others. */
export function reachOf(shares: readonly ReceivedShare[], album: string): Reach {
  const own: string[] = [];
  let others = false;
  for (const share of shares) {
    if (share.object.id !== album) continue;
    if (share.subject.startsWith(ACCOUNT)) own.push(share.id);
    else others = true;
  }
  return { own, others };
}

/** How the member reaches `album`; it needs no right on the album beyond seeing it. */
export async function reach(api: ApiAccess, album: string, signal: AbortSignal): Promise<Reach> {
  return reachOf(await sharesWithMe(api, signal), album);
}

/** Ends the member's shares. One that is gone already counts as ended. */
export async function leave(
  api: ApiAccess,
  own: readonly string[],
  signal: AbortSignal,
): Promise<void> {
  for (const id of own) {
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

/** What the dialog asks, by how the album reaches the member and the photos others then lose. */
export function question(title: string, reach: Reach, lost: number | "some" = 0): string {
  if (reach.others)
    return `Leave “${title}”? It is also shared with everyone in the household, so you will still see it.`;
  const asked = `Leave “${title}”? You will no longer see it.`;
  if (lost !== "some" && lost < 1) return asked;
  const photos =
    lost === "some"
      ? "any photos"
      : lost === 1
        ? "the photo"
        : `the ${new Intl.NumberFormat("en").format(lost)} photos`;
  return `${asked} Others will no longer see ${photos} you added, until the album is shared with you again.`;
}

/** What the dialog says when the album cannot be left. */
export const cannotLeave = (title: string): string =>
  `“${title}” is shared with everyone in the household, so you cannot leave it.`;
