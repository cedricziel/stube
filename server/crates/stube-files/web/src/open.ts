/** Opening files (files design D21 "Open with", spec `files-web-ui` "Open with"). */
import type { FileNode, Opener } from "./api.ts";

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

/**
 * How a file is shown; `picture` is one the server made of a type few browsers draw, `letter` the
 * text it reads from an office document.
 */
export type Preview = "image" | "picture" | "audio" | "video" | "pdf" | "text" | "letter";

const IMAGES = [
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/avif",
];

/** Read as text; `note-read.ts` says which of them a member sees formatted. */
const TEXTS = ["text/plain", "text/markdown", "text/x-markdown"];

/** Shown as a picture the server makes, to members and to guests of a view link. */
const MADE = ["image/heic", "image/heif"];

/** What the server reads the text of; `document_text.rs` has the same names and types. */
const LETTER_NAMES = /\.(?:docx|odt|pptx|odp)$/i;
const LETTERS = [
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  "application/vnd.oasis.opendocument.text",
  "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  "application/vnd.oasis.opendocument.presentation",
];
const WORKBOOK_NAMES = /\.(?:xlsx|ods)$/i;
const WORKBOOKS = [
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  "application/vnd.oasis.opendocument.spreadsheet",
];

type Named = Pick<FileNode, "name" | "media_type">;

/** Whether the text of `file` is a list of sheets. */
export const isWorkbook = (file: Named): boolean =>
  WORKBOOK_NAMES.test(file.name) ||
  (WORKBOOKS.includes(bare(file.media_type ?? "")) &&
    !LETTER_NAMES.test(file.name));

/** Whether `file`, which a member reads as text, may hold a table. */
export const isCsv = (file: Named): boolean =>
  /\.(?:csv|tsv)$/i.test(file.name) ||
  (!file.name.includes(".") &&
    ["text/csv", "text/tab-separated-values"].includes(
      bare(file.media_type ?? ""),
    ));

/** Read as text by a member whatever the stored type: some systems call CSV a spreadsheet and `.ts` a video. */
const TEXT_NAMES = new Set(
  (
    "txt md markdown csv tsv json jsonl yaml yml toml ini cfg conf env properties log ics vcf xml gpx srt vtt " +
    "css js mjs cjs jsx ts tsx svelte vue py rb rs go java kt swift dart c h cc cpp hpp cs php lua sql sh bash zsh bat ps1 diff patch tex"
  ).split(" "),
);

/** Further text types, for files whose name says nothing. */
const MEMBER_TEXTS = [
  "text/csv",
  "text/tab-separated-values",
  "text/calendar",
  "text/vcard",
  "text/x-vcard",
  "application/json",
  "application/yaml",
];

/** How a signed-in member sees `file` in place, or null for a download only. */
export function memberPreviewOf(file: {
  readonly name: string;
  readonly media_type: string | null;
}): Preview | null {
  const dot = file.name.lastIndexOf(".");
  if (dot >= 0 && TEXT_NAMES.has(file.name.slice(dot + 1).toLowerCase()))
    return "text";
  const mime = bare(file.media_type ?? "");
  if (LETTERS.includes(mime) || LETTER_NAMES.test(file.name) || isWorkbook(file))
    return "letter";
  if (MEMBER_TEXTS.includes(mime)) return "text";
  return previewOf(mime);
}

/**
 * How the viewer shows `mime` in place, or null to offer a download only. Images, media and PDF
 * match the types the server serves inline (files design D7); SVG and HTML are never rendered.
 */
export function previewOf(type: string | null): Preview | null {
  if (type === null) return null;
  const mime = bare(type);
  if (IMAGES.includes(mime)) return "image";
  if (MADE.includes(mime)) return "picture";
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
