/** How the Files window shows sizes, dates and kinds. */
import type { IconName, MenuItem } from "@stube/ui";
import type { FileNode } from "./api.ts";
import { pathLabels } from "./shared-space.ts";
import type { FilesTexts } from "./texts/files.ts";

const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"] as const;

/** A window's formatters, built once for its locale and time zone. */
export class Formats {
  readonly #units: Intl.NumberFormat[];
  readonly #date: Intl.DateTimeFormat;
  readonly #time: Intl.DateTimeFormat;
  readonly #list: Intl.ListFormat;
  readonly #thisYear: Intl.DateTimeFormat;
  readonly #anyYear: Intl.DateTimeFormat;
  readonly #year: Intl.DateTimeFormat;
  readonly collator: Intl.Collator;

  constructor(locale: string, timeZone: string) {
    this.#units = UNITS.map(
      (unit, i) =>
        new Intl.NumberFormat(locale, {
          style: "unit",
          unit,
          unitDisplay: i === 0 ? "long" : "short",
          maximumFractionDigits: i === 0 ? 0 : 1,
        }),
    );
    this.#date = new Intl.DateTimeFormat(locale, {
      dateStyle: "medium",
      timeStyle: "short",
      timeZone,
    });
    this.#time = new Intl.DateTimeFormat(locale, {
      timeStyle: "short",
      timeZone,
    });
    this.#list = new Intl.ListFormat(locale);
    this.#thisYear = new Intl.DateTimeFormat(locale, {
      month: "short",
      day: "numeric",
      timeZone,
    });
    this.#anyYear = new Intl.DateTimeFormat(locale, {
      dateStyle: "medium",
      timeZone,
    });
    this.#year = new Intl.DateTimeFormat("en-US", {
      year: "numeric",
      timeZone,
    });
    this.collator = new Intl.Collator(locale, {
      numeric: true,
      sensitivity: "base",
    });
  }

  /** Names joined as the locale writes a list, e.g. "a, b and c". */
  list(names: readonly string[]): string {
    return this.#list.format(names);
  }

  /** Decimal units, as desktop file managers show them: 2 500 000 bytes is 2.5 MB. */
  size(bytes: number | null): string {
    if (bytes === null) return "";
    let value = bytes;
    let unit = 0;
    // Compare the shown value, so 999.96 kB moves up to "1 MB" instead of showing "1,000 kB".
    while (Math.round(value * 10) / 10 >= 1000 && unit < UNITS.length - 1) {
      value /= 1000;
      unit += 1;
    }
    return (this.#units[unit] ?? this.#units[0])?.format(value) ?? "";
  }

  date(iso: string): string {
    return this.#date.format(new Date(iso));
  }

  /** From one time to another, with the day once when it is the same: "Today, 10:40 – 11:05". `today` is the word for it. */
  span(from: string, to: string, today: string, now = new Date()): string {
    const [start, end] = [new Date(from), new Date(to)];
    const day = this.#anyYear.format(now);
    return this.#anyYear.format(start) === day &&
      this.#anyYear.format(end) === day
      ? `${today}, ${this.#time.formatRange(start, end)}`
      : this.#date.formatRange(start, end);
  }

  /** The day alone, without the year while it is this one. */
  day(iso: string, now = new Date()): string {
    const at = new Date(iso);
    const format =
      this.#year.format(at) === this.#year.format(now)
        ? this.#thisYear
        : this.#anyYear;
    return format.format(at);
  }
}

/** A short kind, as Details and a screen reader say it. */
export function kindOf(node: FileNode, kinds: FilesTexts["kinds"]): string {
  if (node.kind === "folder") return kinds.folder;
  const type = node.media_type ?? "";
  if (type.startsWith("image/")) return kinds.image;
  if (type.startsWith("audio/")) return kinds.audio;
  if (type.startsWith("video/")) return kinds.video;
  if (type === "application/pdf") return kinds.pdf;
  if (type.startsWith("text/")) return kinds.text;
  return kinds.file;
}

const ARCHIVES = new Set([
  "application/gzip",
  "application/vnd.rar",
  "application/x-7z-compressed",
  "application/x-bzip2",
  "application/x-gzip",
  "application/x-rar-compressed",
  "application/x-tar",
  "application/x-xz",
  "application/zip",
  "application/zstd",
]);

/** The icon of a file's type; the server's `icon_for` gives other modules the same one. */
export function iconOf(node: {
  readonly kind: FileNode["kind"];
  readonly media_type: string | null;
}): IconName {
  if (node.kind === "folder") return "folder";
  const type = node.media_type ?? "";
  if (type.startsWith("image/")) return "photos";
  if (type.startsWith("audio/")) return "music";
  if (type.startsWith("video/")) return "video";
  if (type === "application/pdf") return "file-pdf";
  if (
    type.startsWith("text/") ||
    type === "application/json" ||
    type === "application/xml"
  )
    return "file-text";
  if (ARCHIVES.has(type)) return "archive";
  return "file";
}

export type SortKey = "name" | "modified" | "size";

/** Folders first, then by `key`; names break ties. */
export function sortNodes(
  nodes: readonly FileNode[],
  key: SortKey,
  descending: boolean,
  collator: Intl.Collator,
): FileNode[] {
  const by = (a: FileNode, b: FileNode): number => {
    if (key === "modified")
      return Date.parse(a.modified_at) - Date.parse(b.modified_at);
    if (key === "size") return (a.size ?? 0) - (b.size ?? 0);
    return 0;
  };
  return [...nodes].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "folder" ? -1 : 1;
    const order = by(a, b) || collator.compare(a.name, b.name);
    return descending ? -order : order;
  });
}

/** The sort after choosing `key`: the same key flips the order, another starts ascending. */
export const nextSort = (
  current: { readonly sort: SortKey; readonly descending: boolean },
  key: SortKey,
): { sort: SortKey; descending: boolean } =>
  key === current.sort
    ? { sort: key, descending: !current.descending }
    : { sort: key, descending: false };

/** The sorts, in the order of the columns. */
export const SORTS: readonly SortKey[] = ["name", "modified", "size"];

/** The sorts in a menu, for a list too narrow for the heading of each column. */
export const sortItems = (
  sort: SortKey,
  descending: boolean,
  onsort: (key: SortKey) => void,
  sorts: FilesTexts["sorts"],
): MenuItem[] =>
  SORTS.map((key) => ({
    id: `sort-${key}`,
    label:
      key === sort
        ? `${sorts[key].label} (${sorts[key][descending ? "down" : "up"]})`
        : sorts[key].label,
    ...(key === sort ? { icon: "check" as const } : {}),
    onselect: () => {
      onsort(key);
    },
  }));

/** Breadcrumbs for a trail of folders; every one but the last links to `href`. */
export const crumbsOf = (
  trail: readonly FileNode[],
  label: (node: FileNode) => string,
  href: (node: FileNode) => string,
): { label: string; href?: string }[] =>
  pathLabels(trail, label).map((name, i) => {
    const node = trail[i];
    return node && i < trail.length - 1
      ? { label: name, href: href(node) }
      : { label: name };
  });

/** Whether the words on a scan were read; undefined for other files and an unknown status. */
export const scanStatus = (
  node: FileNode,
  scan: Readonly<Partial<Record<string, string>>>,
): string | undefined => node.scan_text && scan[node.scan_text];

/** What a folder holds, as a row says it; empty when the server gives no count. */
export function holds(
  node: FileNode,
  showHidden: boolean,
  t: FilesTexts["folder"],
): string {
  if (!node.child_count) return "";
  const { shown, hidden } = node.child_count;
  const count = shown + (showHidden ? (hidden ?? 0) : 0);
  if (count >= 1000) return t.holds("999+", false);
  if (count === 0) return t.holdsNothing;
  return t.holds(String(count), count === 1);
}

/** How much larger than usual the browser's font is. The columns are in `rem` and widen with it. */
export const fontGrowth = (): number =>
  Math.max(
    1,
    parseFloat(getComputedStyle(document.documentElement).fontSize) / 16 || 1,
  );
