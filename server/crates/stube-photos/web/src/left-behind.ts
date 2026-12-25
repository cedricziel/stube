import type { ApiAccess } from "@stube/sdk";
import { throwProblem } from "./timeline.ts";

/** A shared album whose owner left the household, as a household owner sees it. */
export interface LeftBehindAlbum {
  readonly id: string;
  readonly title: string;
  /** Who left, `stube:core:account:<uuid>`. */
  readonly left_by: string;
  readonly everyone_in_household: boolean;
  /** How many people see it; null for everyone in the household. */
  readonly people?: number | null;
}

const BASE = "/api/photos/v1/albums/left-behind";
const LOAD_FAILED = "The albums could not be loaded";

async function readAll<T>(api: ApiAccess, path: string, signal: AbortSignal): Promise<T[]> {
  const items: T[] = [];
  let cursor: string | null = null;
  do {
    const query: string = cursor === null ? "" : `?${new URLSearchParams({ cursor }).toString()}`;
    const response: Response = await api.fetch(`${path}${query}`, { signal });
    if (!response.ok) return throwProblem(response, LOAD_FAILED);
    const page = (await response.json()) as { items: T[]; next_cursor?: string | null };
    items.push(...page.items);
    cursor = page.next_cursor ?? null;
  } while (cursor !== null);
  return items;
}

/** All of them. Anyone but a household owner is refused. */
export const listLeftBehind = (api: ApiAccess, signal: AbortSignal): Promise<LeftBehindAlbum[]> =>
  readAll<LeftBehindAlbum>(api, BASE, signal);

/** The names of people who left, by account id. A list that cannot be read is an empty one. */
export async function formerNames(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReadonlyMap<string, string>> {
  try {
    const members = await readAll<{ id: string; display_name: string }>(
      api,
      "/api/v1/household/former-members",
      signal,
    );
    return new Map(members.map((member) => [member.id, member.display_name]));
  } catch {
    return new Map();
  }
}

/** Ends the album for everyone who sees it. One that is gone already is done. */
export async function deleteLeftBehind(
  api: ApiAccess,
  id: string,
  key: string,
  signal: AbortSignal,
): Promise<void> {
  const local = id.slice(id.lastIndexOf(":") + 1);
  const response = await api.fetch(`${BASE}/${encodeURIComponent(local)}`, {
    method: "DELETE",
    headers: { "idempotency-key": `"${key}"` },
    signal,
  });
  if (!response.ok && response.status !== 404) {
    await throwProblem(response, "The album could not be deleted");
  }
}

export const audienceOf = (album: LeftBehindAlbum): string =>
  album.everyone_in_household
    ? "Everyone in the household sees it"
    : album.people === 1
      ? "1 person sees it"
      : `${String(album.people ?? 0)} people see it`;
