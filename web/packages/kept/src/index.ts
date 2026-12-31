/**
 * The storage of text that the server has not confirmed (`files-offline-notes`, "Keep unsaved text
 * on the device"). Notes writes it. The shell only counts and deletes it when somebody signs out,
 * so it needs no key and cannot read a text. Nothing here logs.
 */
import type { SessionInfo } from "@stube/sdk";

export type Who = Pick<SessionInfo, "kind" | "accountId" | "householdId">;

/** One person on this server, and one household of theirs. Both are hashes. */
export interface Place {
  readonly owner: string;
  readonly scope: string;
}

export interface Row extends Place {
  readonly id: string;
  /** A hash of the note, so that two texts of one note count once. */
  readonly note: string;
  readonly iv: Uint8Array<ArrayBuffer>;
  readonly data: ArrayBuffer;
}

/** How many notes have unsaved text on this device. */
export interface Unsaved {
  readonly here: number;
  /** In other households of the same person. */
  readonly elsewhere: number;
}

const DATABASE = "stube-notes";
export const KEYS = "keys";
export const TEXTS = "texts";

export async function hashOf(...parts: readonly string[]): Promise<string> {
  const bytes = new TextEncoder().encode(JSON.stringify(parts));
  const hash = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(hash), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}

export const answer = <T>(request: IDBRequest<T>): Promise<T> =>
  new Promise((done, failed) => {
    request.onsuccess = () => {
      done(request.result);
    };
    request.onerror = () => {
      failed(request.error ?? new Error("Storage failed"));
    };
  });

export const ended = (change: IDBTransaction): Promise<void> =>
  new Promise((done, failed) => {
    change.oncomplete = () => {
      done();
    };
    change.onabort = change.onerror = () => {
      failed(change.error ?? new Error("Storage failed"));
    };
  });

/** Longer than any browser needs. One whose storage hangs must not hold up a sign-out. */
const PATIENCE = 5000;

export async function database(): Promise<IDBDatabase> {
  const request = indexedDB.open(DATABASE, 1);
  request.onupgradeneeded = () => {
    request.result.createObjectStore(KEYS);
    request.result.createObjectStore(TEXTS, {
      keyPath: ["owner", "scope", "id"],
    });
  };
  let late = false;
  const db = await new Promise<IDBDatabase>((done, failed) => {
    const timer = setTimeout(() => {
      late = true;
      failed(new Error("Storage did not answer"));
    }, PATIENCE);
    answer(request)
      .then((opened) => {
        if (late) opened.close();
        else done(opened);
      }, failed)
      .finally(() => {
        clearTimeout(timer);
      });
  });
  // A later version of Stube in another tab must not wait for this one.
  db.onversionchange = () => {
    db.close();
  };
  return db;
}

/** Undefined for somebody without an account. */
export async function placeOf({
  kind,
  accountId,
  householdId,
}: Who): Promise<Place | undefined> {
  if (kind !== "user" || !accountId || !householdId) return undefined;
  return {
    owner: await hashOf(location.origin, accountId),
    scope: await hashOf(location.origin, accountId, householdId),
  };
}

/** Everything whose key begins with `parts`: an array sorts after every string. */
export const under = (...parts: readonly string[]): IDBKeyRange =>
  IDBKeyRange.bound([...parts], [...parts, []]);

/** What this person has here. Never says anything about another person. */
export async function unsaved(who: Who): Promise<Unsaved> {
  const none: Unsaved = { here: 0, elsewhere: 0 };
  try {
    const place = await placeOf(who);
    if (!place) return none;
    const db = await database();
    try {
      const rows = (await answer(
        db.transaction(TEXTS).objectStore(TEXTS).getAll(under(place.owner)),
      )) as Row[];
      const notes = (here: boolean): number =>
        new Set(
          rows
            .filter((row) => (row.scope === place.scope) === here)
            .map((row) => row.note),
        ).size;
      return { here: notes(true), elsewhere: notes(false) };
    } finally {
      db.close();
    }
  } catch {
    // Without storage nothing is kept.
    return none;
  }
}

/** Deletes all of this person's texts with their keys, so that no open window can add one. */
export async function forget(who: Who): Promise<boolean> {
  try {
    const place = await placeOf(who);
    if (!place) return true;
    const db = await database();
    try {
      const change = db.transaction([KEYS, TEXTS], "readwrite");
      change.objectStore(KEYS).delete(under(place.owner));
      change.objectStore(TEXTS).delete(under(place.owner));
      await ended(change);
      return true;
    } finally {
      db.close();
    }
  } catch {
    return false;
  }
}
