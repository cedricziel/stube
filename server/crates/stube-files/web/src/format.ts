/** How the Files window shows sizes, dates and kinds. */
import type { IconName } from "@stube/ui";
import type { FileNode } from "./api.ts";

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;

/** Decimal units, as file managers on the desktop show them: 2 500 000 bytes is 2.5 MB. */
export function formatSize(bytes: number | null, locale: string): string {
  if (bytes === null) return "";
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < UNITS.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: UNITS[unit],
    unitDisplay: "short",
    maximumFractionDigits: unit === 0 ? 0 : 1,
  }).format(value);
}

export function formatDate(
  iso: string,
  locale: string,
  timeZone: string,
): string {
  return new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone,
  }).format(new Date(iso));
}

/** A short kind for the list's Kind column. */
export function kindOf(node: FileNode): string {
  if (node.kind === "folder") return "Folder";
  const type = node.media_type ?? "";
  if (type.startsWith("image/")) return "Image";
  if (type.startsWith("audio/")) return "Audio";
  if (type.startsWith("video/")) return "Video";
  if (type === "application/pdf") return "PDF";
  if (type.startsWith("text/")) return "Text";
  return "File";
}

export function iconOf(node: FileNode): IconName {
  if (node.kind === "folder") return "folder";
  const type = node.media_type ?? "";
  if (type.startsWith("image/")) return "photos";
  if (type.startsWith("audio/")) return "music";
  if (type.startsWith("text/") || type === "application/pdf")
    return "file-text";
  return "file";
}

export type SortKey = "name" | "modified" | "size" | "kind";

/** Folders first, then by `key`; names break ties. */
export function sortNodes(
  nodes: readonly FileNode[],
  key: SortKey,
  descending: boolean,
  locale: string,
): FileNode[] {
  const collator = new Intl.Collator(locale, { numeric: true, sensitivity: "base" });
  const by = (a: FileNode, b: FileNode): number => {
    switch (key) {
      case "modified":
        return a.modified_at.localeCompare(b.modified_at);
      case "size":
        return (a.size ?? 0) - (b.size ?? 0);
      case "kind":
        return collator.compare(kindOf(a), kindOf(b));
      case "name":
        return 0;
    }
  };
  return [...nodes].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "folder" ? -1 : 1;
    const order = by(a, b) || collator.compare(a.name, b.name);
    return descending ? -order : order;
  });
}
