/**
 * Copy, cut and paste of Files items (files design D21, spec `files-web-ui` "Key bindings").
 *
 * The browser clipboard never carries the items. A copy or cut keeps them here, in memory, and
 * puts only a random token on the clipboard under `MARKER`. A paste acts on what this module
 * holds when the token matches, so text, files or ids that something else put on the clipboard
 * can never choose what is moved or copied, and a copy made for one account is not pasted by
 * another. The server still checks every request.
 */
import type { ObjectRef, SessionInfo } from "@stube/sdk";
import { newKey } from "./api.ts";

/** The clipboard type that carries the token. */
export const MARKER = "application/x-stube-files-clip";

export type ClipMode = "copy" | "cut";

export interface Clip {
  readonly token: string;
  readonly mode: ClipMode;
  readonly items: readonly ObjectRef[];
  readonly account: string;
  readonly household: string;
}

/** The last copy or cut; windows of this page share it, a reload clears it. */
let held: Clip | undefined;

/**
 * Keeps `items` as the clipboard of `session` and answers the token for the browser clipboard.
 * A share link has no account to bind a clipboard to, so it keeps nothing.
 */
export function hold(
  mode: ClipMode,
  items: readonly ObjectRef[],
  session: SessionInfo,
): string | undefined {
  if (session.accountId === null || items.length === 0) return undefined;
  const token = newKey();
  held = {
    token,
    mode,
    items,
    account: session.accountId,
    household: session.householdId,
  };
  return token;
}

/** What `token` names, when it is the latest and `session` is the account and household that made it. */
export function claim(token: string, session: SessionInfo): Clip | undefined {
  if (
    held?.token !== token ||
    held.account !== session.accountId ||
    held.household !== session.householdId
  )
    return undefined;
  return held;
}

/** After a cut was pasted: keeps only the items that may be tried again, and forgets the rest. */
export function keepOnly(token: string, retry: readonly ObjectRef[]): void {
  if (held?.token !== token) return;
  const ids = new Set(retry.map((item) => item.id));
  const items = held.items.filter((item) => ids.has(item.id));
  held = items.length > 0 ? { ...held, items } : undefined;
}

/** The names that go on the clipboard as text, for pasting somewhere that takes text. */
export const nameList = (items: readonly ObjectRef[]): string =>
  items.map((item) => item.title ?? "").join("\n");
