import { type ApiAccess, ProblemError } from "@stube/sdk";
import { newKey, restoreNode } from "./api.ts";
import { isGone } from "./moves.ts";
import type { Entry } from "./places.ts";

export interface RestoredItem {
  readonly entry: Entry;
  readonly name: string;
  readonly parent: string | null;
}

export type RestoreAttempt =
  | { readonly kind: "cancelled" }
  | { readonly kind: "restored"; readonly item: RestoredItem }
  | { readonly kind: "gone"; readonly entry: Entry; readonly error: unknown }
  | { readonly kind: "failed"; readonly entry: Entry; readonly error: unknown };

const definite = (error: unknown): boolean =>
  error instanceof ProblemError &&
  error.status < 500 &&
  error.status !== 408 &&
  error.status !== 429 &&
  !(error.status === 409 && error.type === "urn:stube:problem:conflict");

/** One key for an item's uncertain restore, dropped after success or a definite refusal. */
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

export async function restoreEntry(
  api: ApiAccess,
  entry: Entry,
  keys: RestoreKeys,
  signal: AbortSignal,
): Promise<RestoreAttempt> {
  try {
    const result = await restoreNode(api, entry.id, keys.of(entry.id), signal);
    keys.done(entry.id);
    return { kind: "restored", item: { entry, ...result } };
  } catch (error) {
    if (signal.aborted) return { kind: "cancelled" };
    keys.failed(entry.id, error);
    return isGone(error)
      ? { kind: "gone", entry, error }
      : { kind: "failed", entry, error };
  }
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

export function restoredMessage(item: RestoredItem): string {
  const { entry, name, parent } = item;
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

export function failedMessage(entry: Entry, error: unknown): string {
  return sentence(`${entry.name} could not be restored: ${reasonOf(error)}`);
}

export function goneMessage(entry: Entry): string {
  return `${entry.name} is not in the trash any more.`;
}
