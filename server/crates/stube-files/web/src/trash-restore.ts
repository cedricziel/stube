import { type ApiAccess, ProblemError } from "@stube/sdk";
import { newKey, restoreNode } from "./api.ts";
import { eachInParallel, isGone } from "./moves.ts";
import type { Entry } from "./places.ts";

export interface RestoredItem {
  readonly entry: Entry;
  readonly name: string;
  readonly parent: string | null;
}

export interface FailedRestore {
  readonly entry: Entry;
  readonly error: unknown;
}

export interface SkippedRestore {
  readonly entry: Entry;
}

export interface RestoreResult {
  readonly restored: readonly RestoredItem[];
  readonly gone: readonly FailedRestore[];
  readonly failed: readonly FailedRestore[];
  readonly skipped: readonly SkippedRestore[];
}

const definite = (error: unknown): boolean =>
  error instanceof ProblemError &&
  error.status < 500 &&
  error.status !== 408 &&
  error.status !== 429 &&
  !(error.status === 409 && error.type === "urn:stube:problem:conflict");

/** One key for each item's uncertain restore, dropped after success or a definite refusal. */
export class RestoreKeys {
  readonly #keys = new Map<string, string>();

  of(id: string): string {
    let key = this.#keys.get(id);
    if (key === undefined) {
      key = newKey();
      this.#keys.set(id, key);
    }
    return key;
  }

  done(id: string): void {
    this.#keys.delete(id);
  }

  failed(id: string, error: unknown): void {
    if (definite(error)) this.done(id);
  }
}

/** The root-first path of a folder entry, including visible or truncated `…/` ancestors. */
function visibleFolderPath(entry: Entry): string | undefined {
  if (entry.kind !== "folder") return undefined;
  if (entry.detail === "") return `${entry.name}/`;
  const parent = entry.detail.endsWith("/") ? entry.detail : `${entry.detail}/`;
  return `${parent}${entry.name}/`;
}

/** Visible ancestors: supplied IDs when present, otherwise visible original-path components. */
function visibleDepth(entry: Entry): number {
  if (entry.originalAncestorIds !== undefined)
    return entry.originalAncestorIds.length;
  return entry.detail.split("/").filter((part) => part !== "" && part !== "…")
    .length;
}

/**
 * Restores selected folders in stable shallowest-visible-depth order, then the selected files at
 * most four at a time. A failed folder skips its selected descendants rather than letting them
 * fall back to the space root. Servers that send `originalAncestorIds` use those IDs alone; older
 * servers trust a known direct parent ID while visible paths guard indirect or missing IDs.
 */
export async function restoreEntries(
  api: ApiAccess,
  entries: readonly Entry[],
  keys: RestoreKeys,
  signal: AbortSignal,
): Promise<RestoreResult> {
  const stopped = (): boolean => signal.aborted;
  const folders = entries.filter((entry) => entry.kind === "folder");
  const files = entries.filter((entry) => entry.kind !== "folder");
  const orderedFolders = folders
    .map((folder, index) => ({ folder, index, depth: visibleDepth(folder) }))
    .sort((a, b) => a.depth - b.depth || a.index - b.index)
    .map(({ folder }) => folder);

  const answers = new Map<string, { name: string; parent: string | null }>();
  const failures: FailedRestore[] = [];
  const skipped: SkippedRestore[] = [];
  const blocked = new Set<string>();
  const failedPaths: string[] = [];

  const isBlocked = (entry: Entry): boolean => {
    if (entry.originalAncestorIds !== undefined)
      return entry.originalAncestorIds.some((id) => blocked.has(id));
    if (typeof entry.parent === "string") {
      if (blocked.has(entry.parent)) return true;
      return failedPaths.some(
        (path) => path !== entry.detail && entry.detail.startsWith(path),
      );
    }
    return failedPaths.some((path) => entry.detail.startsWith(path));
  };
  const block = (entry: Entry): void => {
    blocked.add(entry.id);
    const path = visibleFolderPath(entry);
    if (path) failedPaths.push(path);
  };
  const skip = (entry: Entry): void => {
    skipped.push({ entry });
    if (entry.kind === "folder") block(entry);
  };
  const send = async (batch: readonly Entry[]): Promise<void> => {
    if (batch.length === 0 || stopped()) return;
    const bad = await eachInParallel(
      batch,
      async (entry) => {
        answers.set(
          entry.id,
          await restoreNode(api, entry.id, keys.of(entry.id), signal),
        );
      },
      signal,
    );
    for (const { item, error } of bad) {
      failures.push({ entry: item, error });
      keys.failed(item.id, error);
      block(item);
    }
    for (const entry of batch) if (answers.has(entry.id)) keys.done(entry.id);
  };

  for (const folder of orderedFolders) {
    if (stopped()) break;
    if (isBlocked(folder)) {
      skip(folder);
      continue;
    }
    await send([folder]);
  }
  const sendFiles: Entry[] = [];
  for (const file of files) {
    if (isBlocked(file)) skip(file);
    else sendFiles.push(file);
  }
  await send(sendFiles);

  if (stopped()) return { restored: [], gone: [], failed: [], skipped: [] };
  const restored = entries.flatMap((entry) => {
    const answer = answers.get(entry.id);
    return answer ? [{ entry, ...answer }] : [];
  });
  return {
    restored,
    gone: failures.filter(({ error }) => isGone(error)),
    failed: failures.filter(({ error }) => !isGone(error)),
    skipped,
  };
}

export type RestoredDestination = "previous" | "main" | null;

/** Where the server put the item, as far as both parent ids are known. */
export function destinationOf(
  entry: Entry,
  parent: string | null,
): RestoredDestination {
  if (typeof entry.parent !== "string" || parent === null) return null;
  return entry.parent === parent ? "previous" : "main";
}

export function restoredMessage(
  restored: readonly RestoredItem[],
): string | undefined {
  const first = restored[0];
  if (!first) return undefined;
  if (restored.length === 1) {
    const { entry, name, parent } = first;
    const renamed = name !== entry.name;
    const where = destinationOf(entry, parent);
    const subject = renamed
      ? `${entry.name} restored as ${name}`
      : `${entry.name} restored`;
    if (where === "previous")
      return `${subject} ${renamed ? "in" : "to"} its previous folder.`;
    if (where === "main")
      return `${subject} ${renamed ? "in" : "to"} the main folder instead of its previous folder.`;
    return `${subject}.`;
  }
  let message = `${String(restored.length)} items restored.`;
  const renamed = restored.filter(({ entry, name }) => name !== entry.name);
  if (renamed.length > 0)
    message += ` New names: ${renamed
      .map(({ entry, name }) => `${entry.name} as ${name}`)
      .join(", ")}.`;
  const main = restored.filter(
    ({ entry, parent }) => destinationOf(entry, parent) === "main",
  ).length;
  if (main > 0)
    message += ` ${main === restored.length ? "All went" : `${String(main)} went`} to the main folder instead of the previous folder.`;
  return message;
}

const sentence = (text: string): string =>
  /[.!?]$/.test(text) ? text : `${text}.`;

function reasonOf(error: unknown): string {
  if (!(error instanceof ProblemError))
    return "check the connection and try again";
  if (error.type === "urn:stube:problem:files:read-only")
    return "the destination folder is read-only";
  if (error.type === "urn:stube:problem:forbidden")
    return "you don't have permission to restore it";
  return error.detail ?? error.title;
}

export function deniedRestoreText(
  total: number,
  denied: number,
): string | undefined {
  if (denied === 0) return undefined;
  if (denied < total) return "Some selected items can’t be restored.";
  return total === 1
    ? "You can’t restore this item."
    : "You can’t restore these items.";
}

export function failedMessage(
  failed: readonly FailedRestore[],
): string | undefined {
  if (failed.length === 0) return undefined;
  const groups = new Map<string, FailedRestore[]>();
  for (const failure of failed) {
    const reason = reasonOf(failure.error);
    const group = groups.get(reason);
    if (group) group.push(failure);
    else groups.set(reason, [failure]);
  }
  return [...groups.entries()]
    .map(([reason, items]) =>
      sentence(
        items.length === 1
          ? `${items[0]?.entry.name ?? "1 item"} could not be restored: ${reason}`
          : `${String(items.length)} items could not be restored: ${reason}`,
      ),
    )
    .join(" ");
}

export function goneMessage(
  gone: readonly FailedRestore[],
): string | undefined {
  const first = gone[0];
  if (!first) return undefined;
  if (gone.length === 1)
    return `${first.entry.name} is not in the trash any more.`;
  return `${String(gone.length)} items are not in the trash any more.`;
}

export function skippedMessage(
  skipped: readonly SkippedRestore[],
): string | undefined {
  const first = skipped[0];
  if (!first) return undefined;
  if (skipped.length === 1)
    return `${first.entry.name} was not restored because its parent folder could not be restored.`;
  return `${String(skipped.length)} items were not restored because their parent folder could not be restored.`;
}
