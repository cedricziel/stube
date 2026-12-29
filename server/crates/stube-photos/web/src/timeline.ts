import { ProblemError, type ApiAccess } from "@stube/sdk";
import { thumbHashToDataURL } from "thumbhash";

export interface TimelineBucket {
  readonly key: string;
  readonly count: number;
  readonly etag: string;
}

export interface TimelineAsset {
  readonly id: string;
  readonly taken_local: string;
  /** Set when no capture date is known: the instant of the file, which `taken_local` then shows in UTC. */
  readonly file_date?: string;
  readonly w: number | null;
  readonly h: number | null;
  readonly kind: "photo" | "video";
  readonly duration_ms?: number | null;
  /** The caller may play this photo's Live Photo clip; absent counts as false. */
  readonly has_motion?: boolean;
  readonly favourite: boolean;
  /** The caller archived this asset; absent from a server that does not list it yet. */
  readonly archived?: boolean;
  readonly thumbhash: string | null;
  readonly thumb_v: string;
  /** In an album's list, the account that added it; absent from a server that does not say. */
  readonly added_by?: string | null;
  /** In an album's list, new to the caller since their last look. */
  readonly new?: boolean;
}

export interface TimelineResponse<T> {
  readonly unchanged: boolean;
  readonly etag: string | null;
  readonly value: T | null;
}

const BASE = "/api/photos/v1/timeline/buckets";

const queryFor = (view: string, kind: string | null): string => {
  const query = new URLSearchParams({ view });
  if (kind) query.set("kind", kind);
  return `?${query.toString()}`;
};

export const throwProblem = async (
  response: Response,
  title = "The timeline could not be loaded",
): Promise<never> => {
  const problem = await ProblemError.fromResponse(response);
  if (problem) throw problem;
  throw new ProblemError(
    {
      type: "about:blank",
      title,
      status: response.status,
      detail: response.statusText || undefined,
    },
    response,
  );
};

export async function fetchBuckets(
  api: ApiAccess,
  view: string,
  kind: string | null,
  etag: string | null,
  signal: AbortSignal,
): Promise<TimelineResponse<readonly TimelineBucket[]>> {
  const headers = new Headers();
  if (etag) headers.set("If-None-Match", etag);
  const response = await api.fetch(`${BASE}${queryFor(view, kind)}`, {
    headers,
    signal,
  });
  if (response.status === 304)
    return { unchanged: true, etag, value: null };
  if (!response.ok) return throwProblem(response);
  const body = (await response.json()) as { buckets: readonly TimelineBucket[] };
  return {
    unchanged: false,
    etag: response.headers.get("ETag"),
    value: body.buckets,
  };
}

export async function fetchBucketContents(
  api: ApiAccess,
  bucket: TimelineBucket,
  view: string,
  kind: string | null,
  etag: string | null,
  signal: AbortSignal,
): Promise<TimelineResponse<readonly TimelineAsset[]>> {
  const headers = new Headers();
  if (etag) headers.set("If-None-Match", etag);
  const path = `${BASE}/${encodeURIComponent(bucket.key)}${queryFor(view, kind)}`;
  const response = await api.fetch(path, { headers, signal });
  if (response.status === 304) return { unchanged: true, etag, value: null };
  if (!response.ok) return throwProblem(response);
  const body = (await response.json()) as { items: readonly TimelineAsset[] };
  return {
    unchanged: false,
    etag: response.headers.get("ETag") ?? bucket.etag,
    value: body.items,
  };
}

export function thumbHashDataUrl(encoded: string | null): string | null {
  if (!encoded) return null;
  try {
    const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
    return thumbHashToDataURL(bytes);
  } catch {
    return null;
  }
}

/** The local UUID of a global asset id, as the module's own REST paths take it. */
export const localId = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

const mediaVariantPath = (asset: TimelineAsset, variant: "thumb" | "preview"): string =>
  `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}/thumbnail/${variant}?v=${encodeURIComponent(asset.thumb_v)}`;

const mediaVariantUrl = (api: ApiAccess, asset: TimelineAsset, variant: "thumb" | "preview"): string =>
  api.mediaUrl(mediaVariantPath(asset, variant));

export const thumbnailPath = (asset: TimelineAsset): string => mediaVariantPath(asset, "thumb");

export const thumbnailUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  mediaVariantUrl(api, asset, "thumb");

export const previewUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  mediaVariantUrl(api, asset, "preview");

/** The path of the asset's own file; `v` names the content version. */
export const originalPath = (asset: TimelineAsset): string =>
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
  `/api/photos/v1/assets/${encodeURIComponent(localId(asset.id))}/motion`;

export const motionUrl = (api: ApiAccess, asset: TimelineAsset): string =>
  api.mediaUrl(motionPath(asset));

export const PREVIEW_UNAVAILABLE = "Preview unavailable";
export const PREVIEW_UNAVAILABLE_SUFFIX = `, ${PREVIEW_UNAVAILABLE.toLowerCase()}`;

/** A capture time without a zone, or an instant in the viewer's zone, in words; the text itself when it is no time. */
export function takenText(
  taken: string,
  timeStyle: "short" | "medium",
  locale?: string,
): string {
  const wall = new Date(taken.replace(" ", "T"));
  return Number.isNaN(wall.getTime())
    ? taken
    : new Intl.DateTimeFormat(locale, { dateStyle: "long", timeStyle }).format(wall);
}

/** What an asset is called: its kind and when it was taken, to the minute, in the viewer's locale. */
export const assetLabel = (asset: TimelineAsset, locale?: string): string => {
  const kind = asset.kind === "video" ? "Video" : "Photo";
  return asset.file_date === undefined
    ? `${kind} from ${takenText(asset.taken_local, "short", locale)}`
    : `${kind}, file from ${takenText(asset.file_date, "short", locale)}`;
};

/** The local part of a global asset id, as the timeline tile's DOM id uses it. */
export const tileId = (asset: TimelineAsset): string => `asset-${localId(asset.id)}`;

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
  if (width >= 960) return { columns: Math.max(4, Math.floor(width / baseRow)), rowHeight: baseRow };
  const columns = width < 560 ? 3 : Math.max(4, Math.floor(width / baseRow));
  return { columns, rowHeight: Math.max(touchTarget, (width - inset) / columns) };
}

export function estimateRows(count: number, columns: number): number {
  return Math.max(1, Math.ceil(count / Math.max(columns, 1)));
}

export function monthLabel(key: string, locale?: string): string {
  const [yearText, monthText] = key.split("-");
  const date = new Date(Number(yearText), Number(monthText) - 1, 1);
  return new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }).format(date);
}

/** A month in two short words, one above the other, for a strip too narrow for them side by side. */
export function monthShort(key: string, locale?: string): readonly [month: string, year: string] {
  const [year = "", month = ""] = key.split("-");
  const date = new Date(Number(year), Number(month) - 1, 1);
  return [new Intl.DateTimeFormat(locale, { month: "short" }).format(date), `’${year.slice(-2)}`];
}
