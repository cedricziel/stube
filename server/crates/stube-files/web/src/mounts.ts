/** What the Mounts page and the banner in a mounted folder say about a mount. */
import { ProblemError } from "@stube/sdk";
import type { AvailableMount, Mount, MountScan, ScanRequest } from "./api.ts";
import type { MountsTexts } from "./texts/mounts-en.ts";

export interface Advice {
  /** What is wrong and what a person can do about it. */
  readonly text: string;
  /** The way out, where Files has one. */
  readonly action?: { readonly label: string; readonly body: ScanRequest };
}

/** What is wrong with `mount`, or null. */
export function adviceOf(
  mount: Mount,
  locale: string,
  t: MountsTexts["advice"],
): Advice | null {
  const check = { label: t.check, body: {} };
  if (mount.state === "removal_held" && mount.held_removals !== null) {
    const count = mount.held_removals;
    const shown = count.toLocaleString(locale);
    return {
      text: t.held(count, shown),
      action: {
        label: t.remove(count, shown),
        body: { confirm_removals: count },
      },
    };
  }
  if (mount.state === "ready" && mount.problem === "scan_failed")
    return { text: t.unfinished };
  if (mount.state !== "unavailable") return null;
  switch (mount.problem) {
    case "not_allowed":
      return { text: t.notOffered };
    case "server_folder":
      return { text: t.serverFolder };
    case "replaced":
      return {
        text: t.replaced,
        action: { label: t.useNew, body: { accept_new_root: true } },
      };
    case "empty":
      return {
        text: t.empty(mount.entries, mount.entries.toLocaleString(locale)),
        action: check,
      };
    case "unreadable":
      return { text: t.unreadable, action: check };
    case "missing":
      return { text: t.missing, action: check };
    default:
      return { text: t.back, action: check };
  }
}

/** One line on how `mount` is doing, with `date` as the last scan reads. */
export function stateOf(
  mount: Mount,
  locale: string,
  date: string | null,
  t: MountsTexts["state"],
): string {
  const shown = mount.entries.toLocaleString(locale);
  switch (mount.state) {
    case "scanning":
      return t.scanning(mount.entries, shown);
    case "detaching":
      return t.detaching(mount.entries, shown);
    case "unavailable":
      return t.unavailable;
    case "removal_held":
      return t.held;
    case "ready":
      return t.ready(mount.entries, shown, date);
  }
}

/** What the last scan left out, in words, or null. */
export function leftOut(
  scan: MountScan | null,
  formats: { list(items: readonly string[]): string },
  locale: string,
  { kinds, leftOut: said }: MountsTexts,
): string | null {
  if (!scan) return null;
  const counts: readonly [number, readonly string[]][] = [
    [scan.skipped_symlinks, kinds.link],
    [scan.skipped_other_filesystems, kinds.otherDisk],
    [scan.skipped_invalid_names, kinds.name],
    [scan.skipped_too_deep, kinds.deep],
    [scan.skipped_special, kinds.special],
  ];
  const parts = counts
    .filter(([count]) => count > 0)
    .map(
      ([count, [one, many]]) =>
        `${count.toLocaleString(locale)} ${(count === 1 ? one : many) ?? ""}`,
    );
  return parts.length === 0 ? null : said(formats.list(parts));
}

/** The server's name for a folder as a person would write it: `media-disk` is "Media disk". */
export function nameOf(configId: string): string {
  const words = configId.replaceAll("-", " ").trim() || configId;
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** The name of a folder that can be attached: as the server admin wrote it, if they did. */
export const offerName = ({ config_id, label }: AvailableMount): string =>
  label === config_id ? nameOf(config_id) : label;

/** What to say when a scan of `name` was refused. */
export function refusalOf(
  error: unknown,
  name: string,
  t: MountsTexts,
): string {
  if (!(error instanceof ProblemError)) return t.notScanned(name);
  return error.type === "urn:stube:problem:files:mount-not-ready"
    ? t.notReady(name)
    : t.refused(error.message);
}
