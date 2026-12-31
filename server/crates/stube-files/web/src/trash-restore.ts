import { type ApiAccess, ProblemError } from "@stube/sdk";
import { newKey, restoreNode } from "./api.ts";
import { eachInParallel, isGone } from "./moves.ts";
import type { Entry } from "./places.ts";
import type { TrashTexts } from "./texts/trash-en.ts";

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

const TOAST_LIMIT = 500;

const segmenter =
  typeof Intl.Segmenter === "function"
    ? new Intl.Segmenter(undefined, { granularity: "grapheme" })
    : undefined;

function ellipsize(text: string, max: number): string {
  if (max <= 0) return "";
  if (text.length <= max) return text;
  if (max === 1) return "…";
  const parts = segmenter
    ? Array.from(segmenter.segment(text), ({ segment }) => segment)
    : Array.from(text);
  let out = "";
  for (const part of parts) {
    if (out.length + part.length > max - 1) break;
    out += part;
  }
  return `${out}…`;
}

/** The name an item has now, if it is not the one it had. */
const newName = ({ entry, name }: RestoredItem): string | undefined =>
  name === entry.name ? undefined : name;

const itemRestoredMessage = (item: RestoredItem, t: TrashTexts): string =>
  t.restored(
    item.entry.name,
    newName(item),
    destinationOf(item.entry, item.parent),
  );

function fitItemMessage(
  item: RestoredItem,
  max: number,
  t: TrashTexts,
): string | undefined {
  const full = itemRestoredMessage(item, t);
  if (full.length <= max) return full;
  const renamed = newName(item) !== undefined;
  const where = destinationOf(item.entry, item.parent);
  /** What the names leave of the message. */
  const remaining =
    max - t.restored("", renamed ? "" : undefined, where).length;
  if (remaining < (renamed ? 4 : 1)) return undefined;
  if (!renamed)
    return t.restored(ellipsize(item.entry.name, remaining), undefined, where);
  let oldCap = Math.min(
    item.entry.name.length,
    Math.max(2, Math.floor(remaining / 2)),
  );
  let newCap = Math.min(item.name.length, remaining - oldCap);
  let spare = remaining - oldCap - newCap;
  if (spare > 0 && oldCap < item.entry.name.length) {
    const grow = Math.min(spare, item.entry.name.length - oldCap);
    oldCap += grow;
    spare -= grow;
  }
  if (spare > 0 && newCap < item.name.length)
    newCap += Math.min(spare, item.name.length - newCap);
  return t.restored(
    ellipsize(item.entry.name, oldCap),
    ellipsize(item.name, newCap),
    where,
  );
}

function ordinaryRestored({ entry, name, parent }: RestoredItem): boolean {
  return name === entry.name && destinationOf(entry, parent) === "previous";
}

/** What `say` says of `count` items; nothing of none. */
const some = (count: number, say: (count: number) => string): string =>
  count === 0 ? "" : say(count);

function boundedRestoredMessage(
  restored: readonly RestoredItem[],
  t: TrashTexts,
): string {
  const prioritized = restored.filter((item) => !ordinaryRestored(item));
  const ordinary = some(
    restored.length - prioritized.length,
    t.restoredBack,
  );
  const withAllPriority = [
    ...prioritized.map((item) => itemRestoredMessage(item, t)),
    ordinary,
  ]
    .filter(Boolean)
    .join(" ");
  if (withAllPriority.length <= TOAST_LIMIT) return withAllPriority;
  const maxOmitted = some(prioritized.length, t.moreRestored);
  const tailReserve = [ordinary, maxOmitted].filter(Boolean).join(" ");
  const detailBudget =
    TOAST_LIMIT - (tailReserve.length > 0 ? tailReserve.length + 1 : 0);
  const details: string[] = [];
  let used = 0;
  let included = 0;
  for (const item of prioritized) {
    const spacer = details.length > 0 ? 1 : 0;
    const room = detailBudget - used - spacer;
    if (room <= 0) break;
    const full = itemRestoredMessage(item, t);
    if (full.length > room && room < 120) break;
    const fitted = full.length <= room ? full : fitItemMessage(item, room, t);
    if (fitted === undefined) break;
    details.push(fitted);
    used += spacer + fitted.length;
    included += 1;
  }
  return [
    details.join(" "),
    ordinary,
    some(prioritized.length - included, t.moreRestored),
  ]
    .filter(Boolean)
    .join(" ");
}

export function restoredMessage(
  restored: readonly RestoredItem[],
  t: TrashTexts,
): string | undefined {
  const first = restored[0];
  if (!first) return undefined;
  if (restored.length === 1)
    return (
      fitItemMessage(first, TOAST_LIMIT, t) ??
      ellipsize(itemRestoredMessage(first, t), TOAST_LIMIT)
    );
  if (restored.every(ordinaryRestored))
    return t.allRestored(restored.length);
  const full = restored
    .map((item) => itemRestoredMessage(item, t))
    .join(" ");
  if (full.length <= TOAST_LIMIT) return full;
  return boundedRestoredMessage(restored, t);
}

function reasonOf(error: unknown, { why }: TrashTexts): string {
  if (!(error instanceof ProblemError)) return why.noAnswer;
  if (error.type === "urn:stube:problem:files:read-only") return why.readOnly;
  if (error.type === "urn:stube:problem:forbidden") return why.forbidden;
  return why.other(error.detail ?? error.title);
}

export const deniedRestoreText = (
  total: number,
  denied: number,
  t: TrashTexts,
): string | undefined => (denied === 0 ? undefined : t.denied(total, denied));

function failedGroups(
  failed: readonly FailedRestore[],
  t: TrashTexts,
): [string, FailedRestore[]][] {
  const groups = new Map<string, FailedRestore[]>();
  for (const failure of failed) {
    const reason = reasonOf(failure.error, t);
    const group = groups.get(reason);
    if (group) group.push(failure);
    else groups.set(reason, [failure]);
  }
  return [...groups.entries()];
}

const failedMessage = (
  failed: readonly FailedRestore[],
  t: TrashTexts,
): string =>
  failedGroups(failed, t)
    .map(([reason, items]) =>
      t.failed(items[0]?.entry.name, items.length, reason),
    )
    .join(" ");

function fitFailureGroup(
  count: number,
  reason: string,
  max: number,
  t: TrashTexts,
): string | undefined {
  const full = t.failed(undefined, count, reason);
  if (full.length <= max) return full;
  const room = max - t.failed(undefined, count, "").length;
  if (room < 1) return undefined;
  return t.failed(undefined, count, ellipsize(reason, room));
}

export function restoreErrorMessage(
  gone: readonly FailedRestore[],
  failed: readonly FailedRestore[],
  skipped: readonly SkippedRestore[],
  t: TrashTexts,
): string | undefined {
  const goneText = some(gone.length, (count) => t.gone(undefined, count));
  const skippedText = some(skipped.length, (count) =>
    t.skipped(undefined, count),
  );
  const failedText = failedMessage(failed, t);
  const parts = [
    gone.length === 1 ? t.gone(gone[0]?.entry.name, 1) : goneText,
    failedText,
    skipped.length === 1
      ? t.skipped(skipped[0]?.entry.name, 1)
      : skippedText,
  ].filter(Boolean);
  if (parts.length === 0) return undefined;
  const full = parts.join(" ");
  if (full.length <= TOAST_LIMIT) return full;
  const withSummaries = [goneText, failedText, skippedText]
    .filter(Boolean)
    .join(" ");
  if (withSummaries.length <= TOAST_LIMIT) return withSummaries;
  const groups = failedGroups(failed, t);
  const maxOmitted = some(failed.length, t.moreFailed);
  const detailBudget =
    TOAST_LIMIT - goneText.length - skippedText.length - maxOmitted.length - 3;
  const details: string[] = [];
  let used = 0;
  let includedItems = 0;
  for (const [reason, items] of groups) {
    const spacer = details.length > 0 ? 1 : 0;
    const room = detailBudget - used - spacer;
    if (room <= 0) break;
    const fitted = fitFailureGroup(items.length, reason, room, t);
    if (fitted === undefined) break;
    details.push(fitted);
    used += spacer + fitted.length;
    includedItems += items.length;
  }
  return [
    goneText,
    details.join(" "),
    some(failed.length - includedItems, t.moreFailed),
    skippedText,
  ]
    .filter(Boolean)
    .join(" ");
}
