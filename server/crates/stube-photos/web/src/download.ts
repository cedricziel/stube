import { ProblemError, type ApiAccess } from "@stube/sdk";
import { saveBlob, clipName, filenameFrom } from "./save.ts";
import { localId, motionPath, originalPath, throwProblem, type TimelineAsset } from "./timeline.ts";

/** What to download: the photos a selection holds, or one album. */
export type Target =
  | { readonly assets: readonly TimelineAsset[] }
  | { readonly album: string };

/** What `POST /downloads` answers: where to get the ZIP, and what is in it. */
export interface Made {
  readonly download: string;
  readonly name: string;
  readonly items: number;
  readonly bytes: number;
}

export type Outcome =
  /** The server made an address for no photo at all; nothing was opened. */
  | { readonly kind: "nothing" }
  /** The browser was handed the address. */
  | { readonly kind: "started"; readonly coming: string }
  /** One photo went as the file itself; `clipGone` when its clip could not be had. */
  | { readonly kind: "file"; readonly clipGone: boolean }
  /** The album or the photos are gone, or something else kept the download from starting. */
  | { readonly kind: "gone" | "failed" };

const SIZE_UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;

/** A byte count in decimal units, such as "1.8 GB". */
export function sizeText(count: number, locale?: string): string {
  let unit = 0;
  let value = count;
  // Compare the shown value, so 999.96 MB moves up to "1 GB" instead of showing "1,000 MB".
  while (Math.round(value * 10) / 10 >= 1000 && unit < SIZE_UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: SIZE_UNITS[unit],
    unitDisplay: unit === 0 ? "long" : "short",
    maximumFractionDigits: 1,
  }).format(value);
}

/** What is coming. "About": things can change until the bytes are read. */
export function comingText(items: number, bytes: number, locale?: string): string {
  const count = `${new Intl.NumberFormat(locale).format(items)} ${items === 1 ? "item" : "items"}`;
  return `${count}, about ${sizeText(bytes, locale)}`;
}

const PATH = "/api/photos/v1/downloads";

/** Asks for an address; a problem of the server is thrown as a `ProblemError`. */
export async function ask(api: ApiAccess, target: Target, signal: AbortSignal): Promise<Made> {
  const body =
    "album" in target
      ? { album: target.album }
      : { assets: target.assets.map((asset) => asset.id) };
  const response = await api.fetch(PATH, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) return await throwProblem(response, "The download could not be made");
  return (await response.json()) as Made;
}

/**
 * Hands the address to the browser as a download, which streams it to disk without the page
 * holding any byte. A link click that follows the request is allowed to start a download on a
 * phone, where `window.open` is not.
 */
export function open(api: ApiAccess, made: Made): void {
  const link = document.createElement("a");
  link.href = api.mediaUrl(made.download);
  link.download = made.name;
  link.rel = "noopener";
  link.click();
}

/** Whether `asset` is downloaded as it is, with no ZIP: one photo or video, a Live Photo included. */
const alone = (target: Target): target is { assets: readonly [TimelineAsset] } =>
  "assets" in target && target.assets.length === 1;

/**
 * One photo as its own file, and for a Live Photo its clip after it, as the viewer does. A clip
 * that is gone or that the member may not get never keeps the still from being saved; any other
 * failure saves nothing.
 */
export async function saveOriginal(
  api: ApiAccess,
  asset: TimelineAsset,
  signal: AbortSignal,
): Promise<boolean> {
  const response = await api.fetch(originalPath(asset), { signal });
  if (!response.ok) return await throwProblem(response, "The original could not be downloaded");
  const blob = await response.blob();
  const name = filenameFrom(response.headers.get("content-disposition"), localId(asset.id));
  let clip: { blob: Blob; name: string } | undefined;
  let clipGone = false;
  if (asset.kind === "photo" && asset.has_motion === true) {
    const motion = await api.fetch(motionPath(asset), { signal });
    if (motion.status === 404 || motion.status === 403) clipGone = true;
    else if (!motion.ok) return await throwProblem(motion, "The motion clip could not be downloaded");
    else clip = { blob: await motion.blob(), name: clipName(name, motion.headers.get("content-type")) };
  }
  if (signal.aborted) return false;
  saveBlob(blob, name);
  if (clip) saveBlob(clip.blob, clip.name);
  return clipGone;
}

/** Downloads `target`: one photo as itself, anything else as the ZIP the server streams. */
export async function download(
  api: ApiAccess,
  target: Target,
  signal: AbortSignal,
  locale?: string,
): Promise<Outcome> {
  try {
    return await start(api, target, signal, locale);
  } catch (error) {
    return { kind: error instanceof ProblemError && error.status === 404 ? "gone" : "failed" };
  }
}

async function start(
  api: ApiAccess,
  target: Target,
  signal: AbortSignal,
  locale?: string,
): Promise<Outcome> {
  if (alone(target)) {
    const [asset] = target.assets;
    return { kind: "file", clipGone: await saveOriginal(api, asset, signal) };
  }
  const made = await ask(api, target, signal);
  if (made.items === 0) return { kind: "nothing" };
  if (signal.aborted) return { kind: "nothing" };
  open(api, made);
  return { kind: "started", coming: comingText(made.items, made.bytes, locale) };
}
