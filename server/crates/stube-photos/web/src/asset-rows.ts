/** The words of the info panel; fetched when it first opens. */
import { noCaptureDate, type AssetDetails } from "./asset.ts";
import { en } from "./texts/en.ts";
import type { PhotosTexts } from "./texts/index.ts";
import { dayText, takenText } from "./timeline.ts";

const join = (
  separator: string,
  ...parts: readonly (string | null | undefined)[]
): string => parts.filter((part): part is string => !!part).join(separator);

/**
 * The capture time in the viewer's locale, with the capture offset or that it is unknown, and where a
 * guess comes from. Without a capture date it is the day the photo is listed under.
 */
export function takenLabel(
  details: AssetDetails,
  locale?: string,
  texts: PhotosTexts = en,
): string {
  if (noCaptureDate(details))
    return `${dayText(details.taken_local, locale)} ${texts.details.fileDay}`;
  const date = takenText(details.taken_local, "medium", locale);
  const minutes = details.tz_offset_min;
  if (minutes == null)
    return `${date} ${details.sources.taken === "file-name" ? texts.details.fileName : texts.details.unknownZone}`;
  const hours = String(Math.floor(Math.abs(minutes) / 60)).padStart(2, "0");
  const rest = String(Math.abs(minutes) % 60).padStart(2, "0");
  return `${date} (UTC${minutes < 0 ? "−" : "+"}${hours}:${rest})`;
}

/** The rows of the panel, in order; a row appears only when the response had its data. */
export function detailRows(
  details: AssetDetails,
  locale?: string,
  texts: PhotosTexts = en,
): readonly (readonly [string, string])[] {
  const terms = texts.details;
  const { camera, place, location } = details;
  const exposure = camera.exposure_s;
  const settings = [
    camera.f_number == null ? null : `ƒ/${String(camera.f_number)}`,
    exposure == null
      ? null
      : exposure < 1
        ? `1/${String(Math.round(1 / exposure))} s`
        : `${String(exposure)} s`,
    camera.iso == null ? null : `ISO ${String(camera.iso)}`,
    camera.focal_mm == null ? null : `${String(camera.focal_mm)} mm`,
  ];
  const size =
    details.width != null && details.height != null
      ? `${String(details.width)} × ${String(details.height)}`
      : null;
  const seconds =
    details.duration_ms == null
      ? null
      : `${String(Math.round(details.duration_ms / 1000))} s`;
  const rows: readonly (readonly [string, string | null | undefined])[] = [
    [terms.date, takenLabel(details, locale, texts)],
    [terms.camera, join(" ", camera.make, camera.model)],
    [terms.lens, camera.lens],
    [terms.settings, join(", ", ...settings)],
    [
      terms.place,
      place &&
        join(
          ", ",
          place.city,
          place.region,
          place.country_name ?? place.country,
        ),
    ],
    [
      terms.coordinates,
      location && `${String(location.latitude)}, ${String(location.longitude)}`,
    ],
    [terms.description, details.description],
    [terms.size, join(", ", size, details.kind === "video" ? seconds : null)],
    [terms.file, details.file_name],
    [terms.path, details.file_path],
  ];
  return rows.filter((row): row is readonly [string, string] => !!row[1]);
}
