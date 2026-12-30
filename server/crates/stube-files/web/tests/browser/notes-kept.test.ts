import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { forget, unsaved } from "@stube/kept";
import { type Attempt, hashOf, Kept, type KeptText } from "../../src/notes/kept.ts";

const anna = { kind: "user", accountId: "anna", householdId: "home" } as const;
const ben = { ...anna, accountId: "ben" };
const elsewhere = { ...anna, householdId: "cabin" };

const text = (words: string, more: Partial<KeptText> = {}): KeptText => ({
  note: "SECRET-note",
  book: "SECRET-book",
  parent: "SECRET-folder",
  name: "SECRET-title.md",
  text: words,
  ...more,
});
const attempt = (words: string): Attempt => ({
  parent: null,
  name: "SECRET-title.md",
  text: words,
  key: '"SECRET-key"',
  copyKey: '"SECRET-copy-key"',
});

const open: Kept[] = [];
async function window(
  who: Parameters<typeof Kept.open>[0] = anna,
  signal = new AbortController().signal,
): Promise<Kept> {
  const kept = await Kept.open(who, signal);
  if (!kept) throw new Error("Nothing is kept here");
  open.push(kept);
  return kept;
}
const here = async (who: Parameters<typeof unsaved>[0]): Promise<number> =>
  (await unsaved(who)).here;
const texts = async (kept: Kept): Promise<string[]> =>
  (await kept.take()).map((one) => one.text.text).sort();

/** Everything in the database, as it lies there. */
async function stored(): Promise<{
  keys: { id: string; key: CryptoKey }[];
  rows: Record<string, unknown>[];
}> {
  const db = await new Promise<IDBDatabase>((done, failed) => {
    const request = indexedDB.open("stube-notes");
    request.onsuccess = () => {
      done(request.result);
    };
    request.onerror = () => {
      failed(request.error ?? new Error("failed"));
    };
  });
  const read = (store: string): Promise<never[]> =>
    new Promise((done) => {
      const request = db.transaction(store).objectStore(store).getAll();
      request.onsuccess = () => {
        done(request.result as never[]);
      };
    });
  const [keys, rows] = [await read("keys"), await read("texts")];
  db.close();
  return { keys, rows };
}
const change = async (work: (rows: IDBObjectStore) => void): Promise<void> => {
  const db = await new Promise<IDBDatabase>((done) => {
    const request = indexedDB.open("stube-notes");
    request.onsuccess = () => {
      done(request.result);
    };
  });
  const tx = db.transaction("texts", "readwrite");
  work(tx.objectStore("texts"));
  await new Promise((done) => {
    tx.oncomplete = done;
  });
  db.close();
};

let said: ReturnType<typeof vi.spyOn>[] = [];
beforeEach(() => {
  said = (["log", "info", "warn", "error", "debug"] as const).map((level) =>
    vi.spyOn(console, level),
  );
});
afterEach(async () => {
  for (const level of said) expect(level).not.toHaveBeenCalled();
  vi.restoreAllMocks();
  await Promise.all(open.splice(0).map((kept) => kept.close()));
  await Promise.all([anna, ben, elsewhere].map(forget));
});

it("the_text_returns_once_its_window_is_gone", async () => {
  const first = await window();
  const kept = text("Milk", {
    base: { file: "f", etag: "", hash: await hashOf("Bread") },
    attempt: attempt("Mil"),
  });
  expect(await first.put("one", kept)).toBe(true);
  await first.close();
  expect(await (await window()).take()).toEqual([{ id: "one", text: kept }]);
});

it("the_key_cannot_be_read_out_and_nothing_readable_lies_there", async () => {
  await (await window()).put("one", text("SECRET-words", { attempt: attempt("SECRET-sent") }));
  const { keys, rows } = await stored();
  expect(keys).toHaveLength(1);
  for (const { key } of keys) {
    expect(key.extractable).toBe(false);
    await expect(crypto.subtle.exportKey("raw", key)).rejects.toThrow();
  }
  const lies = rows.map((row) =>
    Object.values(row)
      .map((value) =>
        typeof value === "string" ? value : new TextDecoder().decode(value as ArrayBuffer),
      )
      .join(" "),
  );
  expect(lies).toHaveLength(1);
  expect(lies.join()).not.toMatch(/SECRET|anna|home/);
});

it("another_account_or_household_finds_nothing", async () => {
  const kept = await window();
  await kept.put("one", text("Milk"));
  await kept.close();
  for (const who of [ben, elsewhere]) {
    expect(await here(who)).toBe(0);
    expect(await texts(await window(who))).toEqual([]);
  }
  expect(await here(anna)).toBe(1);
  expect(await texts(await window())).toEqual(["Milk"]);
});

it("two_texts_of_one_note_count_once_and_other_households_apart", async () => {
  const kept = await window();
  await kept.put("one", text("Milk"));
  await kept.put("two", text("Eggs"));
  await kept.put("three", text("Tea", { note: "another" }));
  await (await window(elsewhere)).put("four", text("Wood"));
  await (await window(ben)).put("five", text("Nails"));
  expect(await unsaved(anna)).toEqual({ here: 2, elsewhere: 1 });
  expect(await unsaved(elsewhere)).toEqual({ here: 1, elsewhere: 2 });
  expect(await forget(anna)).toBe(true);
  expect(await unsaved(elsewhere)).toEqual({ here: 0, elsewhere: 0 });
  expect(await unsaved(ben)).toEqual({ here: 1, elsewhere: 0 });
});

it("a_guest_of_a_link_keeps_nothing", async () => {
  const guest = { kind: "link", accountId: null, householdId: "home" } as const;
  expect(await Kept.open(guest, new AbortController().signal)).toBeUndefined();
});

it("a_confirmed_text_is_deleted", async () => {
  const kept = await window();
  await kept.put("one", text("Milk"));
  await kept.confirm("one", "Milk");
  expect((await stored()).rows).toEqual([]);
});

it("newer_text_outlives_an_older_answer", async () => {
  const kept = await window();
  await kept.put("one", text("Milk", { attempt: attempt("Milk") }));
  await kept.put("one", text("Milk and eggs", { attempt: attempt("Milk") }));
  const base = { file: "f", etag: '"2"', hash: await hashOf("Milk") };
  await kept.confirm("one", "Milk", { base, parent: "p", name: "List.md" });
  // An answer to a text of before changes nothing.
  await kept.confirm("one", "Mil");
  await kept.close();
  const [left] = await (await window()).take();
  expect(left?.text).toMatchObject({
    text: "Milk and eggs",
    base,
    parent: "p",
    name: "List.md",
  });
  expect(left?.text.attempt).toBeUndefined();
});

it.each([
  ["nothing was typed after it", "Milk"],
  ["more was typed after it", "Milk and eggs"],
])("a_refused_save_keeps_the_newest_text: %s", async (_, newest) => {
  const kept = await window();
  await kept.put("one", text(newest, { attempt: attempt("Milk") }));
  await kept.refuse("one", "Milk");
  await kept.close();
  const [left] = await (await window()).take();
  expect(left?.text.text).toBe(newest);
  expect(left?.text.attempt).toBeUndefined();
});

it("a_change_right_after_a_write_is_kept_too", async () => {
  const kept = await window();
  let words = "";
  for (const letter of "Milk and eggs") {
    words += letter;
    void kept.put("one", text(words));
    for (let turns = words.length * 3; turns > 0; turns--) await Promise.resolve();
  }
  await kept.close();
  expect(await texts(await window())).toEqual(["Milk and eggs"]);
});

it("the_last_of_many_quick_changes_stays", async () => {
  const kept = await window();
  const writes = ["M", "Mi", "Mil", "Milk"].map((words) => kept.put("one", text(words)));
  expect(await Promise.all(writes)).toEqual([true, true, true, true]);
  await kept.close();
  expect(await texts(await window())).toEqual(["Milk"]);
});

it("another_window_keeps_its_text", async () => {
  const [first, second] = [await window(), await window()];
  await first.put("one", text("Milk"));
  await second.put("two", text("Eggs"));
  expect(await second.take()).toEqual([]);
  expect(await second.put("one", text("Bread"))).toBe(false);
  await second.confirm("two", "Eggs");
  await first.close();
  expect(await texts(second)).toEqual(["Milk"]);
});

it("a_window_that_closed_takes_no_text_again", async () => {
  const first = await window();
  await first.put("one", text("Milk"));
  await first.close();
  expect(await first.put("one", text("Milk and more"))).toBe(false);
  expect(await first.drop("one")).toBe(false);
  expect(await first.take()).toEqual([]);
  // While it closes, too. A window that was about to take them does not hold on to them.
  const second = await window();
  const taking = second.take();
  const closing = second.close();
  expect(await second.put("two", text("Eggs"))).toBe(false);
  await Promise.all([taking, closing]);
  expect(await texts(await window())).toEqual(["Milk"]);
});

it("signing_out_deletes_and_nothing_comes_after_it", async () => {
  const [mine, theirs] = [await window(), await window(ben)];
  await mine.put("one", text("Milk"));
  await theirs.put("two", text("Eggs"));
  expect(await forget(anna)).toBe(true);
  expect(await here(anna)).toBe(0);
  // A window that is still open, before and after the person signs in again.
  expect(await mine.put("one", text("Milk and more"))).toBe(false);
  await window();
  expect(await mine.put("one", text("Milk and more"))).toBe(false);
  expect(await here(anna)).toBe(0);
  expect(await here(ben)).toBe(1);
});

it("a_session_that_ended_keeps_the_text_and_adds_none", async () => {
  const session = new AbortController();
  const kept = await window(anna, session.signal);
  await kept.put("one", text("Milk"));
  session.abort();
  expect(await kept.put("one", text("Somebody else's"))).toBe(false);
  await kept.close();
  expect(await texts(await window())).toEqual(["Milk"]);
});

it("a_text_moved_to_another_place_is_not_opened", async () => {
  const kept = await window();
  await kept.put("one", text("Milk"));
  await kept.close();
  const [row] = (await stored()).rows;
  await change((rows) => {
    rows.put({ ...row, id: "two" });
  });
  expect(await (await window()).take()).toMatchObject([{ id: "one" }]);
});

it("refused_storage_is_told", async () => {
  const opening = vi.spyOn(indexedDB, "open").mockImplementation(() => {
    throw new DOMException("SECRET", "SecurityError");
  });
  expect(await Kept.open(anna, new AbortController().signal)).toBeUndefined();
  expect(await here(anna)).toBe(0);
  opening.mockRestore();

  const kept = await window();
  const putting = vi.spyOn(IDBObjectStore.prototype, "put").mockImplementation(() => {
    throw new DOMException("SECRET", "QuotaExceededError");
  });
  expect(await kept.put("one", text("Milk"))).toBe(false);
  putting.mockRestore();
  // It works again once there is space.
  expect(await kept.put("one", text("Milk"))).toBe(true);
});
