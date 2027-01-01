import type { ApiAccess } from "@stube/sdk";
import { clientOf, type Schemas } from "./client.ts";
import type { Question } from "./mercator.ts";
import { said } from "./texts/index.ts";
import { localId } from "./timeline.ts";
import { readWorld, type World, type WorldFile } from "./world.ts";

export type Cluster = Schemas["PhotosMapCluster"];

/** Where photos in a box of the map were taken, the most photos first. */
export async function listClusters(
  api: ApiAccess,
  { bbox, zoom }: Question,
  signal: AbortSignal,
): Promise<readonly Cluster[]> {
  const { data } = await clientOf(api).GET("/api/photos/v1/map/clusters", {
    params: { query: { bbox, zoom } },
    signal,
    failure: said("The map could not be loaded"),
  });
  return data.clusters;
}

/** The shipped map, kept for the next time the screen opens. */
let world: World | undefined;
export async function loadWorld(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<World> {
  if (world) return world;
  const { data } = await clientOf(api).GET("/api/photos/v1/map/basemap", {
    signal,
    failure: said("The map could not be loaded"),
  });
  // The document calls it a file; its type makes the client read it as JSON.
  world = readWorld(data as unknown as WorldFile);
  return world;
}

/** The closest place that all photos of a cluster share. */
export const placeName = (cluster: Cluster): string | undefined =>
  cluster.place?.city ??
  cluster.place?.region ??
  cluster.place?.country_name ??
  undefined;

/** The newest photo of a cluster, as small as it comes. */
export const clusterUrl = (api: ApiAccess, { cover }: Cluster): string =>
  api.mediaUrl(
    // eslint-disable-next-line stube/generated-client -- the address of a picture
    `/api/photos/v1/assets/${encodeURIComponent(localId(cover.id))}/thumbnail/thumb?v=${encodeURIComponent(cover.thumb_v)}`,
  );

/** What an area's page asks the map for: all its photos lie in one cell of the widest grid. */
export const areaQuestion = (area: string): Question => ({
  bbox: area,
  zoom: 0,
});
