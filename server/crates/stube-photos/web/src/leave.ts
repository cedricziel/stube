import type { ApiAccess } from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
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

/** What the dialog asks, by how the album reaches the member. */
export function question(title: string, reach: Reach): string {
  return `Leave “${title}”? ${
    reach.others
      ? "It is also shared with everyone in the household, so you will still see it."
      : "You will no longer see it."
  }`;
}

/** What the dialog says when the album cannot be left. */
export const cannotLeave = (title: string): string =>
  `“${title}” is shared with everyone in the household, so you cannot leave it.`;
