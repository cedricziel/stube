/** Opening files (files design D21 "Open with", spec `files-web-ui` "Open with"). */
import type { Opener } from "./api.ts";

/** `mime` without case and parameters, as the shell compares it. */
const bare = (mime: string): string =>
  (mime.split(";")[0] ?? "").trim().toLowerCase();

/** How closely `pattern` matches `mime`: exact, `type/*`, then `*` + `/*`; null when it does not. */
function rank(pattern: string, mime: string): number | null {
  pattern = pattern.toLowerCase();
  if (pattern === mime) return 0;
  if (pattern === "*/*") return 2;
  return pattern.endsWith("/*") && mime.startsWith(pattern.slice(0, -1))
    ? 1
    : null;
}

/** The modules that open `mime`, best match first, one entry per module, dock order on ties. */
export function openersFor(mime: string, openers: readonly Opener[]): Opener[] {
  const best = new Map<string, { opener: Opener; rank: number }>();
  for (const opener of openers) {
    const r = rank(opener.mime, bare(mime));
    const held = best.get(opener.module);
    if (r !== null && (!held || r < held.rank))
      best.set(opener.module, { opener, rank: r });
  }
  return [...best.values()]
    .sort((a, b) => a.rank - b.rank)
    .map(({ opener }) => opener);
}

export type Preview = "image" | "audio" | "video" | "pdf" | "text";

const IMAGES = [
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/avif",
];

/** Shown as their source text: the viewer never renders Markdown or the HTML inside it. */
const TEXTS = ["text/plain", "text/markdown", "text/x-markdown"];

/**
 * How the viewer shows `mime` in place, or null to offer a download only. Images, media and PDF
 * match the types the server serves inline (files design D7); SVG and HTML are never rendered.
 */
export function previewOf(type: string | null): Preview | null {
  if (type === null) return null;
  const mime = bare(type);
  if (IMAGES.includes(mime)) return "image";
  if (mime.startsWith("audio/")) return "audio";
  if (mime.startsWith("video/")) return "video";
  if (mime === "application/pdf") return "pdf";
  if (TEXTS.includes(mime)) return "text";
  return null;
}

/** A file or folder on a mounted folder. */
export const mounted = (node: { readonly origin: string }): boolean =>
  node.origin === "external";

/** What a shared link says of a file on a mounted folder, whose content it cannot read. */
export const NOT_FROM_LINK = "Can't be downloaded from this link";
