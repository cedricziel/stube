/** Saving files shared into Files (files design D28): what the screen reads off the upload queue. */
import type { Intent } from "@stube/sdk";
import type { UploadItem, UploadState } from "./upload.ts";

/** The files of a share intent; anything else shares none. */
export const sharedFiles = (intent: Intent | null): readonly File[] =>
  intent?.kind === "share" ? (intent.files ?? []) : [];

export interface SaveRow {
  readonly id: string;
  readonly file: File;
  readonly state: UploadState;
  readonly sent: number;
  readonly error: string | null;
}

/**
 * The rows of the items queued for `files` (by item id). The queue drops finished and cancelled
 * items when it empties, so an item it no longer lists was saved unless this screen cancelled it.
 */
export function rowsOf(
  items: readonly UploadItem[],
  files: ReadonlyMap<string, File>,
  cancelled: ReadonlySet<string>,
): SaveRow[] {
  return [...files].map(([id, file]) => {
    const item = items.find((i) => i.id === id);
    if (item) return { id, file, state: item.state, sent: item.sent, error: item.error };
    const state = cancelled.has(id) ? "cancelled" : "done";
    return { id, file, state, sent: state === "done" ? file.size : 0, error: null };
  });
}
