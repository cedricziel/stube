import { ProblemError, type ApiAccess } from "@stube/sdk";
import { saveOriginal } from "./save-original.ts";
import { clientOf, type Schemas } from "./client.ts";
import type { TimelineAsset } from "./timeline.ts";
import { en } from "./texts/en.ts";
import { said, type PhotosTexts } from "./texts/index.ts";

/**
 * What to download: the photos a selection holds, by id, or one album. A selection of exactly one
 * photo that is loaded passes it as `file`, and goes as that file; whatever else is selected, loaded
 * or not, goes as a ZIP of what the ids say.
 */
export type Target =
  | {
      readonly assets: readonly string[];
      readonly file?: TimelineAsset | undefined;
    }
  | { readonly album: string };

/** What `POST /downloads` answers: where to get the ZIP, and what is in it. */
export type Made = Schemas["PhotosDownload"];

export type Outcome =
  /** The server made an address for no photo at all; nothing was opened. */
  | { readonly kind: "nothing" }
  /** The browser was handed the address. */
  | { readonly kind: "started"; readonly coming: string }
  /** One photo went as the file itself; `clipGone` when its clip could not be had. */
  | { readonly kind: "file"; readonly clipGone: boolean }
  /** The album or the photos are gone, or something else kept the download from starting. */
  | { readonly kind: "gone" | "failed" };

const SIZE_UNITS = [
  "byte",
  "kilobyte",
  "megabyte",
  "gigabyte",
  "terabyte",
] as const;

/** A byte count in decimal units, such as "1.8 GB". */
export function sizeText(count: number, locale?: string): string {
  let unit = 0;
  let value = count;
  // Compare the shown value, so 999.96 MB moves up to "1 GB" instead of showing "1,000 MB".
  while (Math.round(value * 10) / 10 >= 1000 && unit < SIZE_UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return (
    new Intl.NumberFormat(locale, {
      style: "unit",
      unit: SIZE_UNITS[unit],
      unitDisplay: unit === 0 ? "long" : "short",
      maximumFractionDigits: 1,
    })
      .format(value)
      // A number and its unit never part at the end of a line.
      .replaceAll(" ", "\u00a0")
  );
}

/** What is coming. "About": things can change until the bytes are read. */
export function comingText(
  items: number,
  bytes: number,
  locale?: string,
  texts: PhotosTexts = en,
): string {
  return texts.download.coming(
    items,
    new Intl.NumberFormat(locale).format(items),
    sizeText(bytes, locale),
  );
}

/** Asks for an address; a problem of the server is thrown as a `ProblemError`. */
export async function ask(
  api: ApiAccess,
  target: Target,
  signal: AbortSignal,
): Promise<Made> {
  const body =
    "album" in target
      ? { album: target.album }
      : { assets: [...target.assets] };
  const { data } = await clientOf(api).POST("/api/photos/v1/downloads", {
    body,
    signal,
    failure: said("The download could not be made"),
  });
  return data;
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

/** The photo that goes as its own file, with no ZIP: the one selected photo, when it is loaded. */
const alone = (target: Target): TimelineAsset | undefined =>
  "assets" in target &&
  target.assets.length === 1 &&
  target.file?.id === target.assets[0]
    ? target.file
    : undefined;

/** Downloads `target`: one photo as itself, anything else as the ZIP the server streams. */
export async function download(
  api: ApiAccess,
  target: Target,
  signal: AbortSignal,
  locale?: string,
  texts: PhotosTexts = en,
): Promise<Outcome> {
  try {
    return await start(api, target, signal, locale, texts);
  } catch (error) {
    return {
      kind:
        error instanceof ProblemError && error.status === 404
          ? "gone"
          : "failed",
    };
  }
}

async function start(
  api: ApiAccess,
  target: Target,
  signal: AbortSignal,
  locale: string | undefined,
  texts: PhotosTexts,
): Promise<Outcome> {
  const file = alone(target);
  if (file)
    return { kind: "file", clipGone: await saveOriginal(api, file, signal) };
  const made = await ask(api, target, signal);
  if (made.items === 0) return { kind: "nothing" };
  if (signal.aborted) return { kind: "nothing" };
  open(api, made);
  return {
    kind: "started",
    coming: comingText(made.items, made.bytes, locale, texts),
  };
}
