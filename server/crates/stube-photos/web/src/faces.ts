import type { ApiAccess } from "@stube/sdk";
import { getContext } from "svelte";
import { clientOf, type Schemas } from "./client.ts";
import { localId } from "./timeline.ts";

/** A face in a photo; `box` is its place in the upright picture, in parts from 0 to 1. */
export type Face = Schemas["PhotosAssetFace"];

/** Under which the window tells its viewers about faces. */
export const FACES = Symbol("photos:faces");

export interface FacesHere {
  /** Whether this session is a member's and the household lets Stube recognise faces. */
  readonly on: boolean;
  /** Opens the photos of a person, by their global id. */
  readonly show: (person: string) => void;
  /** Somebody was named or corrected in a viewer that is closed now. */
  readonly changed: () => void;
}

/** What the window says about faces; nothing for a link. Call it while a component is set up. */
export const facesHere = (): FacesHere | undefined =>
  getContext<FacesHere | undefined>(FACES);

/** Whether the household lets Stube recognise faces; an older server never does. */
export async function facesAreOn(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<boolean> {
  const { data } = await clientOf(api).GET("/api/photos/v1/status", { signal });
  return data.intelligence?.faces?.enabled ?? false;
}

/** The faces in a photo, from left to right. */
export async function readFaces(
  api: ApiAccess,
  asset: string,
  signal: AbortSignal,
): Promise<readonly Face[]> {
  const { data } = await clientOf(api).GET("/api/photos/v1/assets/{id}/faces", {
    params: { path: { id: localId(asset) } },
    signal,
  });
  return data.items;
}
