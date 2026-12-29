/** What the Mounts page and the banner in a mounted folder say about a mount. */
import { ProblemError } from "@stube/sdk";
import type { AvailableMount, Mount, MountScan, ScanRequest } from "./api.ts";

export interface Advice {
  /** What is wrong and what a person can do about it. */
  readonly text: string;
  /** The way out, where Files has one. */
  readonly action?: { readonly label: string; readonly body: ScanRequest };
}

const CHECK = { label: "Check again", body: {} } as const;

const items = (n: number, locale: string): string =>
  `${n.toLocaleString(locale)} ${n === 1 ? "item" : "items"}`;

/** What is wrong with `mount`, or null. */
export function adviceOf(mount: Mount, locale: string): Advice | null {
  if (mount.state === "removal_held" && mount.held_removals !== null) {
    const count = items(mount.held_removals, locale);
    return {
      text: `A scan found ${count} missing from the disk. They stay listed until you confirm.`,
      action: {
        label: `Remove ${count}`,
        body: { confirm_removals: mount.held_removals },
      },
    };
  }
  if (mount.state === "ready" && mount.problem === "scan_failed")
    return {
      text: "The last scan did not finish. New and changed files may be missing.",
    };
  if (mount.state !== "unavailable") return null;
  switch (mount.problem) {
    case "not_allowed":
      return {
        text: "The server admin no longer offers this folder to your household. Ask them, or detach it.",
      };
    case "server_folder":
      return {
        text: "The server admin has to choose another folder for this. Files will not open it until then. Ask them, or detach it.",
      };
    case "replaced":
      return {
        text: "The disk came back as a different disk. Files leaves it alone until you accept it.",
        action: { label: "Use the new disk", body: { accept_new_root: true } },
      };
    case "empty":
      return {
        text: `The folder is empty now, but it held ${items(mount.entries, locale)}. Its disk is probably not connected. Connect it, then check again.`,
        action: CHECK,
      };
    case "unreadable":
      return {
        text: "The server cannot read the folder. Its disk may not answer, or the server may not be allowed to read it.",
        action: CHECK,
      };
    case "missing":
      return {
        text: "The folder is not there. Its disk may be off or not connected. Connect it, then check again.",
        action: CHECK,
      };
    default:
      return { text: "The folder is back. Check again to use it now.", action: CHECK };
  }
}

/** One line on how `mount` is doing, with `date` as the last scan reads. */
export function stateOf(mount: Mount, locale: string, date: string | null): string {
  const found = items(mount.entries, locale);
  switch (mount.state) {
    case "scanning":
      return mount.entries > 0 ? `Scanning · ${found} so far` : "Scanning";
    case "detaching":
      return mount.entries > 0 ? `Detaching · ${found} left` : "Detaching";
    case "unavailable":
      return "Not available";
    case "removal_held":
      return "Waiting for you";
    case "ready":
      return date === null ? found : `${found} · Scanned ${date}`;
  }
}

/** What the last scan left out, in words, or null. */
export function leftOut(scan: MountScan | null, formats: { list(items: readonly string[]): string; }, locale: string): string | null {
  if (!scan) return null;
  const kinds: readonly [number, string, string][] = [
    [scan.skipped_symlinks, "link", "links"],
    [scan.skipped_other_filesystems, "folder on another disk", "folders on another disk"],
    [scan.skipped_invalid_names, "unreadable name", "unreadable names"],
    [scan.skipped_too_deep, "item nested too deep", "items nested too deep"],
    [scan.skipped_special, "special file", "special files"],
  ];
  const parts = kinds
    .filter(([count]) => count > 0)
    .map(([count, one, many]) => `${count.toLocaleString(locale)} ${count === 1 ? one : many}`);
  return parts.length === 0 ? null : `Left out: ${formats.list(parts)}.`;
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
export function refusalOf(error: unknown, name: string): string {
  if (error instanceof ProblemError && error.type === "urn:stube:problem:files:mount-not-ready")
    return `${name} is still not available.`;
  return error instanceof Error ? error.message : `${name} could not be scanned.`;
}
