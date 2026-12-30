/**
 * Dragging nodes between windows (files design D21, spec `files-web-ui` "Drag between windows"):
 * what a drag carries and what a drop on a folder does.
 */
import type {
  ApiAccess,
  DropEffect,
  ObjectPayload,
  ObjectRef,
} from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
import { type FileNode, allowed, copyNode, getNode, moveNode, newKey } from "./api.ts";

/** Object types a Files folder takes; refusing others with a hint is the shell's (design D13). */
export const ACCEPT: readonly string[] = ["files/file", "files/folder"];

export const refOf = (node: FileNode): ObjectRef => ({
  id: node.id,
  type: `files/${node.kind}`,
  title: node.name,
  ...(node.media_type ? { mime: node.media_type } : {}),
});

/** Whether a folder takes dropped items here; an external disk is read-only. */
export const canReceive = (folder: FileNode): boolean =>
  folder.origin === "managed";

/** Why nothing can be added to `folder`, or undefined; `may` is unset until the server has said. */
export function cannotAdd(folder: FileNode, label: string, may?: boolean): string | undefined {
  if (!canReceive(folder)) return `${label} is on an external disk, which is read-only here.`;
  if (may === false) return `You don't have permission to add files to ${label}.`;
  return undefined;
}

/** Asks again right before adding to `folder`, as a picker's answers may be old. */
export async function refusedToAdd(
  api: ApiAccess,
  folder: FileNode,
  label: string,
  signal: AbortSignal,
): Promise<string | undefined> {
  try {
    const [fresh, may] = await Promise.all([
      getNode(api, folder.id, signal),
      allowed(api, "edit", folder.id, signal),
    ]);
    if (canReceive(fresh) && !may)
      return `You no longer have permission to add files to ${label}.`;
    return cannotAdd(fresh, label);
  } catch (error) {
    if (error instanceof ProblemError && error.status === 404) return `${label} no longer exists.`;
    if (error instanceof ProblemError && error.status === 403)
      return `You no longer have access to ${label}.`;
    return `${label} could not be checked. Try again.`;
  }
}

/** Requests at a time; a drop or a selection of thousands must not flood the connection. */
const PARALLEL = 4;

/** How often one item is sent while the server answers that there are too many requests. */
const TRIES = 20;

/** Three seconds, or until `signal` closes. */
const pause = (signal: AbortSignal): Promise<void> =>
  new Promise((resolve) => {
    const end = (): void => {
      clearTimeout(timer);
      signal.removeEventListener("abort", end);
      resolve();
    };
    const timer = setTimeout(end, 3000);
    signal.addEventListener("abort", end);
  });

/** Sends again after a pause while the server answers that there are too many requests. */
async function patiently(send: () => Promise<void>, signal: AbortSignal): Promise<void> {
  for (let tries = 1; tries < TRIES && !signal.aborted; tries += 1) {
    try {
      await send();
      return;
    } catch (error) {
      if (!(error instanceof ProblemError && error.status === 429)) throw error;
    }
    await pause(signal);
  }
  await send();
}

/**
 * Runs `act` on every item, `PARALLEL` at a time; answers the failures and calls `onFailure`
 * as each item finally fails. An item refused because of too many requests is sent again after
 * a pause. A closed `signal` stops early.
 */
export async function eachInParallel<T>(
  items: readonly T[],
  act: (item: T) => Promise<void>,
  signal: AbortSignal,
  onFailure?: (item: T, error: unknown) => void,
): Promise<{ item: T; error: unknown }[]> {
  const failures: { item: T; error: unknown }[] = [];
  let next = 0;
  const worker = async (): Promise<void> => {
    for (
      let item = items[next++];
      item !== undefined && !signal.aborted;
      item = items[next++]
    ) {
      try {
        await patiently(() => act(item), signal);
      } catch (error) {
        failures.push({ item, error });
        onFailure?.(item, error);
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
  return failures;
}

/** Why an action failed, as a person reads it: the server's problem title, else the connection. */
const reasonOf = (error: unknown): string =>
  error instanceof ProblemError ? error.title : "the connection failed";

/** Whether the server says the item no longer exists, so trying it again cannot help. */
export const isGone = (error: unknown): boolean =>
  error instanceof ProblemError && (error.status === 404 || error.status === 410);

/** What failed, as a sentence: the one item by name, or how many. */
export function failureSentence(
  failures: readonly { item: ObjectRef; error: unknown }[],
  verb: string,
): string | undefined {
  const [first] = failures;
  if (!first) return undefined;
  const what =
    failures.length === 1
      ? (first.item.title ?? "One item")
      : `${String(failures.length)} items`;
  return `${what} could not be ${verb}: ${reasonOf(first.error)}`;
}

/**
 * Moves or copies `items` into `folder`, `PARALLEL` at a time; answers which ones went through
 * and which failed with why. The server checks permissions; a refusal comes back as a failure.
 * A closed `signal` stops early and answers nothing done.
 */
export async function transfer(
  api: ApiAccess,
  folder: string,
  items: readonly ObjectRef[],
  effect: DropEffect,
  signal: AbortSignal,
): Promise<{
  done: ObjectRef[];
  failures: { item: ObjectRef; error: unknown }[];
}> {
  const act = effect === "copy" ? copyNode : moveNode;
  const failures = await eachInParallel(
    items,
    (item) => act(api, item.id, folder, signal),
    signal,
  );
  if (signal.aborted) return { done: [], failures: [] };
  const lost = new Set(failures.map(({ item }) => item.id));
  return { done: items.filter((item) => !lost.has(item.id)), failures };
}

/**
 * Moves or copies the dropped Files objects into `folder`; answers what failed, as a sentence.
 * Other modules' objects in the same drag are left alone: a photo's drag carries its file's id
 * beside the asset. Ids in `skip` are left alone too: the folder's ancestors, which cannot move
 * below themselves, and on a move the items already in it.
 */
export async function dropInto(
  api: ApiAccess,
  folder: string,
  payload: ObjectPayload,
  effect: DropEffect,
  signal: AbortSignal,
  skip: ReadonlySet<string> = new Set(),
): Promise<string | undefined> {
  const items = payload.items.filter(
    (item) =>
      ACCEPT.includes(item.type) && item.id !== folder && !skip.has(item.id),
  );
  const { failures } = await transfer(api, folder, items, effect, signal);
  // A closed window aborts what is left; that is not a failure to report.
  return failureSentence(failures, effect === "copy" ? "copied" : "moved");
}

/**
 * The keys of one "Move to…" attempt: one `Idempotency-Key` per item, made when the item is first
 * sent and kept so that "Try again" repeats the same request. It belongs to one destination.
 */
export class MoveKeys {
  readonly #keys = new Map<string, string>();
  readonly destination: string;
  constructor(destination: string) {
    this.destination = destination;
  }
  of(item: string): string {
    let key = this.#keys.get(item);
    if (key === undefined) {
      key = newKey();
      this.#keys.set(item, key);
    }
    return key;
  }
}

/**
 * Moves `items` into `destination` with their attempt's keys. Answers the ids that moved and a
 * sentence for the rest; the server's answer decides, including a 403 or a taken name.
 */
export async function moveItems(
  api: ApiAccess,
  destination: string,
  items: readonly FileNode[],
  keys: MoveKeys,
  signal: AbortSignal,
): Promise<{ moved: string[]; failure: string | undefined }> {
  const failures = await eachInParallel(
    items,
    (item) => moveNode(api, item.id, destination, signal, keys.of(item.id)),
    signal,
  );
  const lost = new Set(failures.map(({ item }) => item.id));
  return {
    moved: items.filter((item) => !lost.has(item.id)).map((item) => item.id),
    failure: failureSentence(
      failures.map(({ item, error }) => ({ item: refOf(item), error })),
      "moved",
    ),
  };
}

/**
 * Why `destination` cannot take `items` that are in `from`, or undefined when it can. `above`
 * are the folders from the space's root down to the destination's parent.
 */
export function refusal(
  destination: FileNode,
  above: readonly FileNode[],
  items: readonly FileNode[],
  from: string,
  labelOf: (node: FileNode) => string,
): string | undefined {
  const name = labelOf(destination);
  if (!canReceive(destination))
    return `${name} is on an external disk, which is read-only here.`;
  if (destination.id === from) return "These items are already in this folder.";
  const moving = new Set(items.map((item) => item.id));
  if (moving.has(destination.id) || above.some((node) => moving.has(node.id)))
    return "A folder cannot be moved into itself.";
  return undefined;
}
