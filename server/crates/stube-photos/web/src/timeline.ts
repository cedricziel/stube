import { ProblemError, type ApiAccess } from "@stube/sdk";
import { en } from "./texts/en.ts";
import { said, translated, type PhotosTexts } from "./texts/index.ts";
import { clientOf, type Schemas } from "./client.ts";
import { thumbHashToDataURL } from "thumbhash";
import { inPageLanguage } from "@stube/ui";

export type TimelineBucket = Schemas["PhotosTimelineBucket"];

type BucketItem = Schemas["PhotosTimelineBucketItem"];

/** A list that does not say whether a photo is archived or moves leaves that out. */
export type TimelineAsset = Omit<BucketItem, "archived" | "has_motion"> &
  Partial<Pick<BucketItem, "archived" | "has_motion">>;

export interface TimelineResponse<T> {
  readonly unchanged: boolean;
  readonly etag: string | null;
  readonly value: T | null;
}

export const throwProblem = async (
  response: Response,
  title = "The timeline could not be loaded",
): Promise<never> => {
  const problem = await ProblemError.fromResponse(response);
  if (problem) throw inPageLanguage(problem);
  throw new ProblemError(
    {
      type: "about:blank",
      title: said(title),
      status: response.status,
      detail: translated() ? undefined : response.statusText || undefined,
    },
    response,
  );
};

const LOAD_FAILED = "The timeline could not be loaded";

/** A view of the timeline, or one person or an area of the map, whose photos the server lists in every view. */
export type Shown =
  string | { readonly person: string } | { readonly bbox: string };

/** What the lists of the timeline are asked with; the server answers 304 while `etag` holds. */
const listOptions = (
  shown: Shown,
  kind: string | null,
  etag: string | null,
  signal: AbortSignal,
  failure: string,
) => ({
  query: {
    ...(typeof shown === "string" ? { view: shown } : shown),
    ...(kind ? { kind } : {}),
  },
  rest: {
    signal,
    failure: said(failure),
    ...(etag ? { init: { headers: { "If-None-Match": etag } } } : {}),
  },
});

const unchanged = (error: unknown): boolean =>
  error instanceof ProblemError && error.status === 304;

export async function fetchBuckets(
  api: ApiAccess,
  shown: Shown,
  kind: string | null,
  etag: string | null,
  signal: AbortSignal,
  failure = LOAD_FAILED,
): Promise<TimelineResponse<readonly TimelineBucket[]>> {
  const { query, rest } = listOptions(shown, kind, etag, signal, failure);
  try {
    const { data, response } = await clientOf(api).GET(
      "/api/photos/v1/timeline/buckets",
      {
        params: { query },
        ...rest,
      },
    );
    return {
      unchanged: false,
      etag: response.headers.get("ETag"),
      value: data.buckets,
    };
  } catch (error) {
    if (unchanged(error)) return { unchanged: true, etag, value: null };
    throw error;
  }
}

export async function fetchBucketContents(
  api: ApiAccess,
  bucket: TimelineBucket,
  shown: Shown,
  kind: string | null,
  etag: string | null,
  signal: AbortSignal,
  failure = LOAD_FAILED,
): Promise<TimelineResponse<readonly TimelineAsset[]>> {
  const { query, rest } = listOptions(shown, kind, etag, signal, failure);
  try {
    const { data, response } = await clientOf(api).GET(
      "/api/photos/v1/timeline/buckets/{key}",
      {
        params: { path: { key: bucket.key }, query },
        ...rest,
      },
    );
    return {
      unchanged: false,
      etag: response.headers.get("ETag") ?? bucket.etag,
      value: data.items,
    };
  } catch (error) {
    if (unchanged(error)) return { unchanged: true, etag, value: null };
    throw error;
  }
}

export function thumbHashDataUrl(
  encoded: string | null | undefined,
): string | null {
  if (!encoded) return null;
  try {
    const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
    return thumbHashToDataURL(bytes);
  } catch {
    return null;
  }
}

/** The local UUID of a global asset id, as the module's own REST paths take it. */
export const localId = (id: string): string =>
  id.slice(id.lastIndexOf(":") + 1);

const mediaVariantPath = (
  asset: TimelineAsset,
  variant: "thumb" | "preview",
): string =>
  // eslint-disable-next-line stube/generated-client -- the address of a picture or video
  `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}/thumbnail/${variant}?v=${encodeURIComponent(asset.thumb_v)}`;

const mediaVariantUrl = (
  api: ApiAccess,
  asset: TimelineAsset,
  variant: "thumb" | "preview",
): string => api.mediaUrl(mediaVariantPath(asset, variant));

export const thumbnailPath = (asset: TimelineAsset): string =>
  mediaVariantPath(asset, "thumb");

export const thumbnailUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  mediaVariantUrl(api, asset, "thumb");

export const previewUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  mediaVariantUrl(api, asset, "preview");

/** The path of the asset's own file; `v` names the content version. */
export const originalPath = (asset: TimelineAsset): string =>
  // eslint-disable-next-line stube/generated-client -- the address of a picture or video
  `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}/original?v=${encodeURIComponent(asset.thumb_v)}`;

/**
 * The asset's own file, which the browser streams with byte ranges. `v` names the content
 * version, so a changed file is a new URL and never the browser's cached decode of the old one.
 */
export const originalUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  api.mediaUrl(originalPath(asset));

/**
 * The Live Photo clip of a photo, built only when the member asks to play it. It carries no
 * version and no hidden flag: the server decides whether this caller may be served the clip.
 */
export const motionPath = (asset: TimelineAsset): string =>
  // eslint-disable-next-line stube/generated-client -- the address of a picture or video
  `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}/motion`;

export const motionUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  api.mediaUrl(motionPath(asset));

/** A capture time without a zone, or an instant in the viewer's zone, in words; the text itself when it is no time. */
export function takenText(
  taken: string,
  timeStyle: "short" | "medium",
  locale?: string,
): string {
  const wall = new Date(taken.replace(" ", "T"));
  return Number.isNaN(wall.getTime())
    ? taken
    : new Intl.DateTimeFormat(locale, { dateStyle: "long", timeStyle }).format(
        wall,
      );
}

/** The day `taken` names, which is the same for every viewer, in words; the text itself when it is no time. */
export function dayText(taken: string, locale?: string): string {
  const day = new Date(`${taken.slice(0, 10)}T00:00:00Z`);
  return Number.isNaN(day.getTime())
    ? taken
    : new Intl.DateTimeFormat(locale, {
        dateStyle: "long",
        timeZone: "UTC",
      }).format(day);
}

/** The heading of a day, "Sun 12 July"; with its year where nothing above it says the year. */
export const dayLabel = (
  date: string,
  locale: string | undefined,
  year = false,
  month: "long" | "short" = "long",
): string =>
  new Intl.DateTimeFormat(locale, {
    weekday: "short",
    day: "numeric",
    month,
    ...(year && { year: "numeric" }),
  }).format(new Date(`${date}T12:00:00`));

/** The height of a day's heading in px, for a line of body text of `line` px. */
export const dayHead = (spaceUnit: number, line: number): number =>
  Math.max(spaceUnit / 2, Math.ceil(line * 1.1) + 4);

/**
 * What an asset is called: its kind and when it was taken, to the minute, in the viewer's locale.
 * Without a capture date it is the day the timeline shows it under, never a time.
 */
export const assetLabel = (
  asset: TimelineAsset,
  locale?: string,
  texts: PhotosTexts = en,
): string => {
  const video = asset.kind === "video";
  return asset.no_capture_date
    ? texts.asset.fileFrom(video, dayText(asset.taken_local, locale))
    : texts.asset.from(video, takenText(asset.taken_local, "short", locale));
};

/** The local part of a global asset id, as the timeline tile's DOM id uses it. */
export const tileId = (asset: TimelineAsset): string =>
  `asset-${localId(asset.id)}`;

/**
 * The grid's columns and row height for a container `width`, of which `inset` is padding the tiles
 * do not use.
 *
 * - Under 560 px: 3 columns.
 * - 560 px up to 960 px: `max(4, floor(width / baseRow))` columns, which is always 4 (a `baseRow` of
 *   192 gives 4 up to 959 px).
 * - From 960 px: `floor(width / baseRow)` columns (never fewer than 4, so at least 5 at 960 px) of
 *   exactly `baseRow`: the desktop grid.
 *
 * Below 960 px tiles are square and fill the width, never smaller than `touchTarget`, so a row is
 * about 140 to 240 px tall (880 px wide: 4 columns of about 208 px) and grows with the width. A
 * scroller that gains or loses a scrollbar therefore changes its row height; the timeline reserves
 * the scrollbar's space (`scrollbar-gutter: stable`) so that the width stays put.
 */
export function gridGeometry(
  width: number,
  baseRow: number,
  touchTarget = 44,
  inset = 0,
): { readonly columns: number; readonly rowHeight: number } {
  if (width >= 960)
    return {
      columns: Math.max(4, Math.floor(width / baseRow)),
      rowHeight: baseRow,
    };
  const columns = width < 560 ? 3 : Math.max(4, Math.floor(width / baseRow));
  return {
    columns,
    rowHeight: Math.max(touchTarget, (width - inset) / columns),
  };
}

export function estimateRows(count: number, columns: number): number {
  return Math.max(1, Math.ceil(count / Math.max(columns, 1)));
}

export function monthLabel(
  key: string,
  locale?: string,
  month: "long" | "short" = "long",
): string {
  const [yearText, monthText] = key.split("-");
  const date = new Date(Number(yearText), Number(monthText) - 1, 1);
  return new Intl.DateTimeFormat(locale, { month, year: "numeric" }).format(
    date,
  );
}
