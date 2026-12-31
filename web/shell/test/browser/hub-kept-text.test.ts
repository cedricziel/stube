import {
  answer,
  database,
  ended,
  forget,
  KEYS,
  placeOf,
  TEXTS,
  unsaved,
  type Unsaved,
  type Who,
} from "@stube/kept";
import { afterEach, expect, it } from "vitest";
import script from "../../../../clients/packages/stube_module/assets/host/kept.js?raw";

const anna: Who = { kind: "user", accountId: "anna", householdId: "home" };
const elsewhere: Who = { ...anna, householdId: "garden" };
const ben: Who = { ...anna, accountId: "ben" };

interface Request {
  readonly account: string;
  readonly household?: string | null;
  readonly forget?: boolean;
}

/** Runs what Hub puts into its empty page. */
function inHub(request: Request): Promise<Unsaved> {
  const element = document.createElement("script");
  element.textContent = `window.hubAsks = ${script.slice(script.indexOf("async ("))}`;
  document.head.append(element);
  element.remove();
  const { hubAsks } = window as unknown as {
    hubAsks: (request: Request) => Promise<Unsaved>;
  };
  return hubAsks(request);
}

async function leave(who: Who, id: string, note = id): Promise<void> {
  const place = await placeOf(who);
  if (!place) throw new Error("no place");
  const db = await database();
  const change = db.transaction([KEYS, TEXTS], "readwrite");
  change.objectStore(KEYS).put({ id: "k" }, [place.owner, place.scope]);
  change.objectStore(TEXTS).put({
    ...place,
    id,
    note,
    iv: new Uint8Array(12),
    data: new ArrayBuffer(8),
  });
  await ended(change);
  db.close();
}

async function keys(): Promise<number> {
  const db = await database();
  const count = await answer(db.transaction(KEYS).objectStore(KEYS).count());
  db.close();
  return count;
}

afterEach(async () => {
  await Promise.all([anna, ben].map(forget));
});

it("hub_leaves_no_empty_storage_behind", async () => {
  // Another test file in this browser may have made it.
  await answer(indexedDB.deleteDatabase("stube-notes"));
  const names = async () =>
    (await indexedDB.databases()).map(({ name }) => name);
  expect(await names()).not.toContain("stube-notes");
  expect(await inHub({ account: "anna", household: "home" })).toEqual({
    here: 0,
    elsewhere: 0,
  });
  expect(await inHub({ account: "anna", forget: true })).toBeTruthy();
  expect(await names()).not.toContain("stube-notes");
});

it("hub_counts_what_the_desktop_counts", async () => {
  await leave(anna, "one", "shopping");
  await leave(anna, "two", "shopping");
  await leave(elsewhere, "three");
  await leave(ben, "four");
  const found = await inHub({ account: "anna", household: "home" });
  expect(found).toEqual({ here: 1, elsewhere: 1 });
  expect(found).toEqual(await unsaved(anna));
  // A sign-in that names no household has none open.
  expect(await inHub({ account: "anna", household: null })).toEqual({
    here: 0,
    elsewhere: 2,
  });
});

it("hub_deletes_one_persons_text_and_key_only", async () => {
  await leave(anna, "one");
  await leave(elsewhere, "two");
  await leave(ben, "three");
  await inHub({ account: "anna", forget: true });
  expect(await unsaved(anna)).toEqual({ here: 0, elsewhere: 0 });
  expect(await unsaved(ben)).toEqual({ here: 1, elsewhere: 0 });
  expect(await keys()).toBe(1);
});
