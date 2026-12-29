import type { ApiAccess } from "@stube/sdk";
import { localId, takenText, throwProblem } from "./timeline.ts";

/** What the info panel shows of `GET /api/photos/v1/assets/{id}`; absent means not returned. */
export interface AssetDetails {
  readonly id: string;
  readonly kind: "photo" | "video";
  readonly file_name: string;
  readonly taken_local: string;
  readonly taken_at?: string;
  readonly tz_offset_min: number | null;
  /** Where values come from; absent from a server that does not say. */
  readonly sources?: { readonly taken: string };
  readonly camera: {
    readonly make: string | null;
    readonly model: string | null;
    readonly lens: string | null;
    readonly f_number: number | null;
    readonly exposure_s: number | null;
    readonly iso: number | null;
    readonly focal_mm: number | null;
  };
  readonly description: string | null;
  readonly width: number | null;
  readonly height: number | null;
  readonly duration_ms: number | null;
  /** The caller may play this photo's Live Photo clip; absent counts as false. */
  readonly has_motion?: boolean;
  readonly location?: {
    readonly latitude: number;
    readonly longitude: number;
    readonly altitude: number | null;
  };
  readonly place?: {
    readonly city: string | null;
    readonly region: string | null;
    readonly country: string | null;
    /** The country by its name, for people; absent when the server has none. */
    readonly country_name?: string;
  };
  readonly file_path?: string;
  /** Present only when the caller has library access through the source file. */
  readonly source?: { readonly file: string };
}

export async function fetchAsset(
  api: ApiAccess,
  asset: { readonly id: string },
  signal: AbortSignal,
): Promise<AssetDetails> {
  const path = `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}`;
  const response = await api.fetch(path, { signal });
  if (!response.ok) return throwProblem(response, "The details could not be loaded");
  return (await response.json()) as AssetDetails;
}

const join = (separator: string, ...parts: readonly (string | null | undefined)[]): string =>
  parts.filter((part): part is string => !!part).join(separator);

/** The instant of the file when it stands in for an unknown capture date. */
export const fileDate = (details: AssetDetails): string | undefined =>
  details.sources?.taken === "file-time" ? details.taken_at : undefined;

/** The capture time in the viewer's locale, with the capture offset or that it is unknown. */
export function takenLabel(details: AssetDetails, locale?: string): string {
  const file = fileDate(details);
  if (file !== undefined)
    return `${takenText(file, "medium", locale)} (no capture date; this is when the file was added or last changed)`;
  const date = takenText(details.taken_local, "medium", locale);
  const minutes = details.tz_offset_min;
  if (minutes === null) return `${date} (time zone unknown)`;
  const hours = String(Math.floor(Math.abs(minutes) / 60)).padStart(2, "0");
  const rest = String(Math.abs(minutes) % 60).padStart(2, "0");
  return `${date} (UTC${minutes < 0 ? "−" : "+"}${hours}:${rest})`;
}

/** The rows of the panel, in order; a row appears only when the response had its data. */
export function detailRows(details: AssetDetails, locale?: string): readonly (readonly [string, string])[] {
  const { camera, place, location } = details;
  const exposure = camera.exposure_s;
  const settings = [
    camera.f_number === null ? null : `ƒ/${String(camera.f_number)}`,
    exposure === null ? null : exposure < 1 ? `1/${String(Math.round(1 / exposure))} s` : `${String(exposure)} s`,
    camera.iso === null ? null : `ISO ${String(camera.iso)}`,
    camera.focal_mm === null ? null : `${String(camera.focal_mm)} mm`,
  ];
  const size =
    details.width !== null && details.height !== null
      ? `${String(details.width)} × ${String(details.height)}`
      : null;
  const seconds = details.duration_ms === null ? null : `${String(Math.round(details.duration_ms / 1000))} s`;
  const rows: readonly (readonly [string, string | null | undefined])[] = [
    ["Date", takenLabel(details, locale)],
    ["Camera", join(" ", camera.make, camera.model)],
    ["Lens", camera.lens],
    ["Settings", join(", ", ...settings)],
    ["Place", place && join(", ", place.city, place.region, place.country_name ?? place.country)],
    ["Coordinates", location && `${String(location.latitude)}, ${String(location.longitude)}`],
    ["Description", details.description],
    ["Size", join(", ", size, details.kind === "video" ? seconds : null)],
    ["File", details.file_name],
    ["Path", details.file_path],
  ];
  return rows.filter((row): row is readonly [string, string] => !!row[1]);
}
