import { ProblemError, type ApiAccess } from "@stube/sdk";
import { clientOf, idempotent, type Schemas } from "./client.ts";
import { localId } from "./timeline.ts";
import { said } from "./texts/index.ts";

/** A shared album whose owner left the household, as a household owner sees it. */
export type LeftBehindAlbum = Schemas["PhotosLeftBehindAlbum"];

const LOAD_FAILED = "The albums could not be loaded";

interface Page<T> {
  readonly items: readonly T[];
  readonly next_cursor?: string | null;
}

/** Every item of a list, over every page. */
async function readAll<T>(
  read: (query: { cursor?: string }) => Promise<Page<T>>,
): Promise<T[]> {
  const items: T[] = [];
  let cursor: string | null = null;
  do {
    const page: Page<T> = await read(cursor === null ? {} : { cursor });
    items.push(...page.items);
    cursor = page.next_cursor ?? null;
  } while (cursor !== null);
  return items;
}

/** All of them. Anyone but a household owner is refused. */
export const listLeftBehind = (
  api: ApiAccess,
  signal: AbortSignal,
): Promise<LeftBehindAlbum[]> =>
  readAll(async (query) => {
    const { data } = await clientOf(api).GET(
      "/api/photos/v1/albums/left-behind",
      {
        params: { query },
        signal,
        failure: said(LOAD_FAILED),
      },
    );
    return data;
  });

/** The names of people who left, by account id. A list that cannot be read is an empty one. */
export async function formerNames(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<ReadonlyMap<string, string>> {
  try {
    // This list is never paged.
    const { data } = await clientOf(api).GET(
      "/api/v1/household/former-members",
      { signal },
    );
    return new Map(
      data.items.map((member) => [member.id, member.display_name]),
    );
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
  failure = "The album could not be deleted",
): Promise<void> {
  try {
    await clientOf(api).DELETE("/api/photos/v1/albums/left-behind/{id}", {
      params: { path: { id: localId(id) }, header: idempotent(key) },
      signal,
      failure: said(failure),
    });
  } catch (error) {
    if (!(error instanceof ProblemError) || error.status !== 404) throw error;
  }
}
