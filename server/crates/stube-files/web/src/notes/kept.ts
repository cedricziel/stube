/**
 * Text that the server has not confirmed, kept in this browser until it has (`files-offline-notes`,
 * "Keep unsaved text on the device"). Everything readable is encrypted with a key that the browser
 * does not give out. Nothing here logs: a failure is an answer, never a message with a text in it.
 */
import type { SessionInfo } from "@stube/sdk";
import { blake3Hex } from "../blake3.ts";

/** The version a text began from. Its text is not kept, only what finds it on the server again. */
export interface Began {
  readonly file: string;
  /** Empty when the version is not known. */
  readonly etag: string;
  readonly hash?: string | undefined;
}

interface Place {
  /** Null when the person cannot see the folder of the note. */
  readonly parent: string | null;
  readonly within?: string | undefined;
  readonly name: string;
}

/** A separate note a text goes on in after a conflict. */
interface CopyRef {
  readonly id: string;
  readonly parent: string | null;
}

/** A save without an answer. Sending exactly this again changes nothing twice. */
export interface Attempt extends Place {
  readonly text: string;
  readonly base?: Began | undefined;
  readonly copy?: CopyRef | undefined;
  readonly reconcile?: true | undefined;
  readonly key: string;
  readonly copyKey: string;
}

export interface KeptText extends Place {
  /** The note as the window knows it. */
  readonly note: string;
  readonly book: string;
  readonly text: string;
  readonly base?: Began | undefined;
  readonly copy?: CopyRef | undefined;
  readonly attempt?: Attempt | undefined;
}

type Who = Pick<SessionInfo, "kind" | "accountId" | "householdId">;

interface Key {
  readonly id: string;
  readonly key: CryptoKey;
}
interface Row {
  readonly scope: string;
  readonly id: string;
  readonly iv: Uint8Array<ArrayBuffer>;
  readonly data: ArrayBuffer;
}

const DATABASE = "stube-notes";
const KEYS = "keys";
const TEXTS = "texts";

export const hashOf = (text: string): Promise<string> => blake3Hex(new Blob([text]));

const answer = <T>(request: IDBRequest<T>): Promise<T> =>
  new Promise((done, failed) => {
    request.onsuccess = () => {
      done(request.result);
    };
    request.onerror = () => {
      failed(request.error ?? new Error("Storage failed"));
    };
  });

const ended = (change: IDBTransaction): Promise<void> =>
  new Promise((done, failed) => {
    change.oncomplete = () => {
      done();
    };
    change.onabort = change.onerror = () => {
      failed(change.error ?? new Error("Storage failed"));
    };
  });

async function database(): Promise<IDBDatabase> {
  const request = indexedDB.open(DATABASE, 1);
  request.onupgradeneeded = () => {
    request.result.createObjectStore(KEYS);
    request.result.createObjectStore(TEXTS, { keyPath: ["scope", "id"] });
  };
  const db = await answer(request);
  // A later version of Stube in another tab must not wait for this one.
  db.onversionchange = () => {
    db.close();
  };
  return db;
}

/** Everything of one person in one household of this server. */
async function scopeOf({ kind, accountId, householdId }: Who): Promise<string | undefined> {
  if (kind !== "user" || !accountId || !householdId) return undefined;
  return hashOf(JSON.stringify([location.origin, accountId, householdId]));
}

const all = (scope: string): IDBKeyRange => IDBKeyRange.bound([scope], [scope, []]);

/** The key of `scope`, made on first use. Of two tabs that make one, the first wins. */
async function keyOf(db: IDBDatabase, scope: string): Promise<Key> {
  const known = await answer(db.transaction(KEYS).objectStore(KEYS).get(scope) as IDBRequest<Key | undefined>);
  if (known) return known;
  const made: Key = {
    id: crypto.randomUUID(),
    key: await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]),
  };
  const change = db.transaction(KEYS, "readwrite");
  const keys = change.objectStore(KEYS);
  const first = await answer(keys.get(scope) as IDBRequest<Key | undefined>);
  if (!first) keys.put(made, scope);
  await ended(change);
  return first ?? made;
}

/** Takes the lock `name` and answers how to give it back; undefined when somebody has it. */
const hold = (name: string): Promise<(() => void) | undefined> =>
  new Promise((given, failed) => {
    navigator.locks
      .request(name, { ifAvailable: true }, (lock) => {
        if (lock)
          return new Promise<void>((release) => {
            given(release);
          });
        given(undefined);
        return undefined;
      })
      .catch(failed);
  });

/** How many unsaved texts this person has here. Never says anything about another person's. */
export async function keptBy(who: Who): Promise<number> {
  try {
    const scope = await scopeOf(who);
    if (!scope) return 0;
    const db = await database();
    try {
      return await answer(db.transaction(TEXTS).objectStore(TEXTS).count(all(scope)));
    } finally {
      db.close();
    }
  } catch {
    return 0;
  }
}

/** Deletes this person's texts with their key, so that no open window can add one. */
export async function forget(who: Who): Promise<boolean> {
  try {
    const scope = await scopeOf(who);
    if (!scope) return true;
    const db = await database();
    try {
      const change = db.transaction([KEYS, TEXTS], "readwrite");
      change.objectStore(KEYS).delete(scope);
      change.objectStore(TEXTS).delete(all(scope));
      await ended(change);
      return true;
    } finally {
      db.close();
    }
  } catch {
    return false;
  }
}

/** The kept texts of one window. Each has a lock, so no other window changes it meanwhile. */
export class Kept {
  readonly #db: IDBDatabase;
  readonly #scope: string;
  readonly #key: Key;
  readonly #signal: AbortSignal;
  readonly #locks = new Map<string, Promise<(() => void) | undefined>>();
  /** What each text should be on the device; null once it is to go. */
  readonly #now = new Map<string, KeptText | null>();
  readonly #running = new Map<string, Promise<boolean>>();
  #closed = false;

  private constructor(db: IDBDatabase, scope: string, key: Key, signal: AbortSignal) {
    this.#db = db;
    this.#scope = scope;
    this.#key = key;
    this.#signal = signal;
  }

  /** Undefined when this browser keeps nothing, or for somebody without an account. */
  static async open(who: Who, signal: AbortSignal): Promise<Kept | undefined> {
    let db: IDBDatabase | undefined;
    try {
      const scope = await scopeOf(who);
      // Browsers offer neither without a secure address.
      if (!scope || !("locks" in navigator) || !("subtle" in crypto)) return undefined;
      db = await database();
      const key = await keyOf(db, scope);
      signal.throwIfAborted();
      return new Kept(db, scope, key, signal);
    } catch {
      db?.close();
      return undefined;
    }
  }

  /** Keeps `text` as `id`. False when it is not on the device. */
  put(id: string, text: KeptText): Promise<boolean> {
    return this.#set(id, text);
  }

  /** Deletes a text the person gave up. */
  drop(id: string): Promise<boolean> {
    return this.#set(id, null);
  }

  /**
   * The server has `sent`. Whatever was typed after it stays, and goes on from `next`. An answer
   * to a text that is not here any more changes nothing.
   */
  confirm(id: string, sent: string, next?: Pick<KeptText, "base" | "copy" | "parent" | "within" | "name">): Promise<boolean> {
    const now = this.#now.get(id);
    if (!now) return Promise.resolve(true);
    if (now.text === sent) return this.#set(id, null);
    if (now.attempt?.text !== sent) return Promise.resolve(true);
    return this.#set(id, { ...now, ...next, attempt: undefined });
  }

  /**
   * The server refused to save `sent`, for one because access ended. The save is not repeated, and
   * the newest text stays, which is `sent` itself when nothing was typed after it.
   */
  refuse(id: string, sent: string): Promise<boolean> {
    const now = this.#now.get(id);
    if (now?.attempt?.text !== sent) return Promise.resolve(true);
    return this.#set(id, { ...now, attempt: undefined });
  }

  /** The person's texts that no window has. They belong to this one from now on. */
  async take(): Promise<{ readonly id: string; readonly text: KeptText }[]> {
    const taken: { id: string; text: KeptText }[] = [];
    try {
      const rows = (): IDBObjectStore => this.#db.transaction(TEXTS).objectStore(TEXTS);
      for (const [, id] of (await answer(rows().getAllKeys(all(this.#scope)))) as [string, string][]) {
        if (this.#locks.has(id) || !(await this.#own(id))) continue;
        if (this.#closed) {
          await this.#leave(id);
          break;
        }
        // Read with the lock: the window that had it may have saved the text by now.
        const row = await answer(rows().get([this.#scope, id]) as IDBRequest<Row | undefined>);
        const text = row && (await this.#open(row));
        if (text && !this.#signal.aborted) {
          this.#now.set(id, text);
          taken.push({ id, text });
        } else await this.#leave(id);
      }
    } catch {
      // What was read so far is still the person's.
    }
    return taken;
  }

  /** Gives the texts back, for the next window. What was put before is written first; nothing is after. */
  async close(): Promise<void> {
    this.#closed = true;
    await Promise.all(this.#running.values());
    await Promise.all([...this.#locks.keys()].map((id) => this.#leave(id)));
    this.#db.close();
  }

  async #own(id: string): Promise<boolean> {
    const lock = this.#locks.get(id) ?? hold(`stube.notes.${this.#scope}.${id}`);
    this.#locks.set(id, lock);
    const release = await lock.catch(() => undefined);
    if (!release) this.#locks.delete(id);
    return release !== undefined;
  }

  async #leave(id: string): Promise<void> {
    const lock = this.#locks.get(id);
    this.#locks.delete(id);
    this.#now.delete(id);
    (await lock?.catch(() => undefined))?.();
  }

  /** One write at a time for each text, and only of the newest. */
  #set(id: string, text: KeptText | null): Promise<boolean> {
    if (this.#closed) return Promise.resolve(false);
    this.#now.set(id, text);
    const running = this.#running.get(id) ?? this.#write(id);
    this.#running.set(id, running);
    return running;
  }

  async #write(id: string): Promise<boolean> {
    await Promise.resolve();
    for (;;) {
      const text = this.#now.get(id);
      let done = false;
      try {
        done = (await this.#own(id)) && (text ? await this.#store(id, text) : await this.#remove(id));
      } catch {
        // Full, or refused by the browser.
      }
      if (this.#now.get(id) !== text) continue;
      // Here and not later: a change after this one starts a write of its own.
      this.#running.delete(id);
      return done;
    }
  }

  #named(id: string): Uint8Array<ArrayBuffer> {
    return new TextEncoder().encode(`${this.#scope} ${id}`);
  }

  async #store(id: string, text: KeptText): Promise<boolean> {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = await crypto.subtle.encrypt(
      { name: "AES-GCM", iv, additionalData: this.#named(id) },
      this.#key.key,
      new TextEncoder().encode(JSON.stringify(text)),
    );
    if (this.#signal.aborted) return false;
    const change = this.#db.transaction([KEYS, TEXTS], "readwrite", { durability: "strict" });
    const known = await answer(change.objectStore(KEYS).get(this.#scope) as IDBRequest<Key | undefined>);
    // Signed out in another tab: the texts are gone and none may come after them.
    if (known?.id !== this.#key.id) return false;
    change.objectStore(TEXTS).put({ scope: this.#scope, id, iv, data } satisfies Row);
    await ended(change);
    return true;
  }

  async #remove(id: string): Promise<boolean> {
    const change = this.#db.transaction(TEXTS, "readwrite", { durability: "strict" });
    change.objectStore(TEXTS).delete([this.#scope, id]);
    await ended(change);
    return true;
  }

  async #open({ id, iv, data }: Row): Promise<KeptText | undefined> {
    try {
      const plain = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv, additionalData: this.#named(id) },
        this.#key.key,
        data,
      );
      return JSON.parse(new TextDecoder().decode(plain)) as KeptText;
    } catch {
      return undefined;
    }
  }
}
