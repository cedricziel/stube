import type { ApiAccess } from "@stube/sdk";
import { clientOf, type Schemas } from "./client.ts";
import { en } from "./texts/en.ts";
import { said } from "./texts/index.ts";
import { localId } from "./timeline.ts";

/** What the info panel shows of `GET /api/photos/v1/assets/{id}`; absent means not returned. */
export type AssetDetails = Schemas["PhotosAsset"];

export async function fetchAsset(
  api: ApiAccess,
  asset: { readonly id: string },
  signal: AbortSignal,
  failure = en.details.failed,
): Promise<AssetDetails> {
  const { data } = await clientOf(api).GET("/api/photos/v1/assets/{id}", {
    params: { path: { id: localId(asset.id) } },
    signal,
    failure: said(failure),
  });
  return data;
}

/** Whether no capture date is known, so that only the day of the file can be shown. */
export const noCaptureDate = (details: AssetDetails): boolean =>
  details.sources.taken === "file-time";
