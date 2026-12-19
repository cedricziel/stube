/** Saving files shared into Files (files design D28): what the screen reads off the upload queue. */
import type { Intent } from "@stube/sdk";
import { type ClaimedUpload, type UploadItem, type UploadState } from "./upload.ts";

/**
 * A share intent as the Android host builds it: `files` it hands over as bytes, and `uploads` it
 * already sent to blob storage, each with the claim to create a file from. `@stube/sdk` has no
 * `uploads` member yet, so Files reads it through this structural type.
 */
type ShareIntent = Extract<Intent, { kind: "share" }> & {
  readonly uploads?: unknown;
};

/** A shared file Files saves: its bytes, or the claim on bytes the host already uploaded. */
export type SharedItem = File | ClaimedUpload;

export const isClaim = (item: SharedItem): item is ClaimedUpload =>
  "blake3" in item;

export interface Shared {
  readonly items: readonly SharedItem[];
  /** Entries of `uploads` that are not a claim; they are skipped. */
  readonly unreadable: number;
}

const HASH = /^[0-9a-f]{64}$/;

/** A claim from untrusted input, or null: the host is another bundle, so nothing is assumed. */
function claimOf(value: unknown): ClaimedUpload | null {
  if (typeof value !== "object" || value === null) return null;
  const { name, type, blake3, size, claimExpiresAt } = value as Record<
    string,
    unknown
  >;
  if (
    typeof name !== "string" ||
    name === "" ||
    typeof type !== "string" ||
    typeof blake3 !== "string" ||
    !HASH.test(blake3) ||
    typeof size !== "number" ||
    !Number.isSafeInteger(size) ||
    size < 0 ||
    typeof claimExpiresAt !== "string"
  )
    return null;
  return { name, type, blake3, size, claimExpiresAt };
}

/** What a share intent hands over: its files, then its claims; anything else shares none. */
export function sharedItems(intent: Intent | null): Shared {
  if (intent?.kind !== "share") return { items: [], unreadable: 0 };
  const { files, uploads } = intent as ShareIntent;
  const claims = Array.isArray(uploads) ? (uploads as unknown[]).map(claimOf) : [];
  return {
    items: [
      ...(files ?? []),
      ...claims.filter((claim): claim is ClaimedUpload => claim !== null),
    ],
    unreadable: claims.filter((claim) => claim === null).length,
  };
}

export interface SaveRow {
  readonly id: string;
  readonly item: SharedItem;
  readonly state: UploadState;
  readonly sent: number;
  readonly error: string | null;
  /** False once only sharing the file again helps. */
  readonly retryable: boolean;
}

/**
 * The rows of the items queued for `shared` (by item id). The queue drops finished and cancelled
 * items when it empties, so an item it no longer lists was saved unless this screen cancelled it.
 */
export function rowsOf(
  items: readonly UploadItem[],
  shared: ReadonlyMap<string, SharedItem>,
  cancelled: ReadonlySet<string>,
): SaveRow[] {
  return [...shared].map(([id, item]) => {
    const queued = items.find((i) => i.id === id);
    if (queued)
      return {
        id,
        item,
        state: queued.state,
        sent: queued.sent,
        error: queued.error,
        retryable: queued.retryable,
      };
    const state = cancelled.has(id) ? "cancelled" : "done";
    return {
      id,
      item,
      state,
      sent: state === "done" ? item.size : 0,
      error: null,
      retryable: true,
    };
  });
}
