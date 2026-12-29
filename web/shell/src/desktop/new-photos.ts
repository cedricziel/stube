/** Home's new photos, by the same rules as Hub's (`stube_core/new_photos.dart`). */
import type { ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { stillIn } from "./household.ts";

type Summary = components["schemas"]["PhotosAlbumSummary"];
type Item = components["schemas"]["PhotosTimelineBucketItem"];
type Api = Pick<ModuleContext["api"], "fetch" | "mediaUrl">;

export interface NewPhotos {
  readonly albumId: string;
  readonly title: string;
  /** How many of the album's pictures are new. */
  readonly count: number;
  readonly changedAt: Date;
  /** Up to five thumbnail addresses, as the album lists the pictures. */
  readonly pictures: readonly string[];
  /**
   * The one person who added them; undefined for several people, an unknown one or when not
   * all new pictures were read.
   */
  readonly from: string | undefined;
}

const uuid = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

const fresh = (album: Summary): number =>
  album.never_opened ? album.count : (album.new_count ?? 0);

/** The album with something new that changed last, from both lists. */
async function newest(
  client: ApiClient<paths>,
  signal: AbortSignal,
): Promise<Summary | undefined> {
  let found: Summary | undefined;
  for (const filter of ["owned", "shared"]) {
    const cursors = new Set<string>();
    let cursor: string | undefined;
    do {
      const { data }: { data: components["schemas"]["PhotosAlbumPage"] } =
        await client.GET("/api/photos/v1/albums", {
          params: {
            query: { filter, limit: 100, ...(cursor ? { cursor } : {}) },
          },
          signal,
        });
      for (const album of data.items)
        if (
          fresh(album) > 0 &&
          (!found ||
            Date.parse(album.updated_at) > Date.parse(found.updated_at))
        )
          found = album;
      cursor = data.next_cursor ?? undefined;
      // A server that repeats a cursor would never end.
      if (cursor !== undefined && cursors.has(cursor)) cursor = undefined;
      if (cursor !== undefined) cursors.add(cursor);
    } while (cursor !== undefined);
  }
  return found;
}

/**
 * The album's new pictures, from its own list, so it shows nothing the album would not. New
 * ones can lie anywhere, so it reads on, for ten pages at most, until it has five.
 */
async function newItems(
  client: ApiClient<paths>,
  album: Summary,
  signal: AbortSignal,
): Promise<Item[]> {
  const found: Item[] = [];
  const cursors = new Set<string>();
  let cursor: string | undefined;
  for (let read = 0; read < 10; read++) {
    const { data }: { data: components["schemas"]["PhotosAlbumAssetPage"] } =
      await client.GET("/api/photos/v1/albums/{id}/assets", {
        params: {
          path: { id: uuid(album.id) },
          query: { limit: 100, ...(cursor ? { cursor } : {}) },
        },
        signal,
      });
    found.push(
      ...data.items.filter(
        (item) => album.never_opened === true || item.new === true,
      ),
    );
    cursor = data.next_cursor ?? undefined;
    if (found.length >= Math.min(5, fresh(album))) break;
    if (cursor === undefined) break;
    if (cursors.has(cursor)) break;
    cursors.add(cursor);
  }
  return found;
}

/** Null when there is nothing new, or nothing of it to draw. Reading marks nothing seen. */
export async function newPhotos(
  api: Api,
  household: string,
  signal: AbortSignal,
): Promise<NewPhotos | null> {
  const client = createApiClient<paths>(api);
  const album = await newest(client, signal);
  if (!album) return null;
  const items = await newItems(client, album, signal);
  if (!items.length) return null;
  // A sender is certain only when no new picture was left unread.
  const [adder, ...others] = new Set(items.map((item) => item.added_by));
  let from: string | undefined;
  if (items.length >= fresh(album) && adder && !others.length) {
    try {
      const { data } = await client.GET("/api/v1/household/members", {
        signal,
      });
      from = data.items.find((member) => member.id === adder)?.display_name;
    } catch (error) {
      // The card names nobody then.
      if (signal.aborted) throw error;
    }
  }
  if (!(await stillIn(client, household, signal))) return null;
  return {
    albumId: album.id,
    title: album.title,
    count: fresh(album),
    changedAt: new Date(album.updated_at),
    pictures: items.slice(0, 5).map((item) =>
      api.mediaUrl(
        // eslint-disable-next-line stube/generated-client -- the browser loads the picture itself
        `/api/photos/v1/assets/${encodeURIComponent(uuid(item.id))}/thumbnail/thumb?v=${encodeURIComponent(item.thumb_v)}`,
      ),
    ),
    from,
  };
}
