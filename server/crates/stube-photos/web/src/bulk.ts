import { ProblemError, type ApiAccess } from "@stube/sdk";
import { SELECTION_CAP } from "./selection.ts";
import { knownValue, type StateFlag } from "./state.ts";
import type { TimelineAsset } from "./timeline.ts";

/** The body of one state write for the selected assets: all of them, or an error before any is sent. */
export function bulkBody(
  ids: readonly string[],
  flag: StateFlag,
  value: boolean,
): { assets: string[]; [flag: string]: unknown } {
  if (ids.length < 1 || ids.length > SELECTION_CAP)
    throw new RangeError(`a state write takes 1 to ${String(SELECTION_CAP)} assets`);
  return { assets: [...ids], [flag]: value };
}

/**
 * What the state route did for each asset: `updated` is done, anything else (not found, or a status
 * this client does not know) counts as gone. Undefined when the answer has no list of results, which
 * says nothing about what was written.
 */
export function parseResults(json: unknown): { updated: number; missing: number } | undefined {
  const results = (json as { results?: unknown } | null)?.results;
  if (!Array.isArray(results)) return undefined;
  const updated = results.filter(
    (result: unknown) => (result as { status?: unknown } | null)?.status === "updated",
  ).length;
  return { updated, missing: results.length - updated };
}

const verb = (flag: StateFlag, value: boolean): string =>
  flag === "favourite" ? (value ? "Favourited" : "Unfavourited") : value ? "Archived" : "Unarchived";

/** What a write did, for the status region. */
export function bulkSummary(
  flag: StateFlag,
  value: boolean,
  updated: number,
  missing: number,
): string {
  const done = `${verb(flag, value)} ${String(updated)} ${updated === 1 ? "photo" : "photos"}`;
  return missing === 0
    ? done
    : `${done}; ${String(missing)} ${missing === 1 ? "is" : "are"} no longer available`;
}

/** What to say when a write failed and the server named no problem. */
export function bulkFailure(flag: StateFlag, value: boolean): string {
  const past = verb(flag, value).toLowerCase();
  return `The photos couldn't be ${past}`;
}

/**
 * The title the server gave the problem, trimmed, or nothing when it gave none. Only an
 * `application/problem+json` object is the server's word (the SDK decides that); a proxy's or a
 * gateway's JSON error is not. The SDK names a problem without a title after the status line, which
 * is not the server's word either, so the title is read from the body itself.
 */
export async function problemTitle(response: Response): Promise<string> {
  if (!(await ProblemError.fromResponse(response))) return "";
  try {
    const body = (await response.clone().json()) as { title?: unknown };
    return typeof body.title === "string" ? body.title.trim() : "";
  } catch {
    return "";
  }
}

/**
 * The actions the selection offers. A change is "Unfavourite" or "Unarchive" only when it undoes
 * the state of every selected asset. Archive is offered only when the list says the archived state
 * of each one (see `knownValue`).
 */
export function bulkLabels(
  items: readonly TimelineAsset[],
  view: string,
): { favourite: "Favourite" | "Unfavourite"; archived: "Archive" | "Unarchive" | undefined } {
  const favourite = items.length > 0 && items.every((item) => item.favourite);
  const archived = items.map((item) => knownValue(item, view, "archived"));
  if (items.length === 0 || archived.includes(undefined))
    return { favourite: favourite ? "Unfavourite" : "Favourite", archived: undefined };
  return {
    favourite: favourite ? "Unfavourite" : "Favourite",
    archived: archived.every((value) => value === true) ? "Unarchive" : "Archive",
  };
}

/** Writes one flag of some assets in one request: what it did, or the words for why it did not. */
export async function writeState(
  api: ApiAccess,
  ids: readonly string[],
  flag: StateFlag,
  value: boolean,
  signal: AbortSignal,
): Promise<{ updated: number; missing: number } | { failed: string }> {
  const failed = (title = "") => ({ failed: title || bulkFailure(flag, value) });
  try {
    const response = await api.fetch("/api/photos/v1/assets/state", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(bulkBody(ids, flag, value)),
      signal,
    });
    if (!response.ok) return failed(await problemTitle(response));
    return parseResults(await response.json()) ?? failed();
  } catch {
    return failed();
  }
}
