import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { chromium, type Browser, type BrowserContext, type Page } from "playwright";
import { afterAll, afterEach, beforeAll, expect, it } from "vitest";

/**
 * Text of Notes that the server does not have, on a real server and in a browser whose pages end
 * without a connection. Runs under `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost` and
 * `STUBE_LIVE_MEMBERS=2`, and is skipped without it.
 */
interface Person {
  readonly cookies: Record<string, string>;
  readonly hub: { readonly access_token: string };
}
interface Live extends Person {
  readonly origin: string;
  readonly other: Person;
}
const file = process.env["STUBE_LIVE"];
const live = file ? (JSON.parse(readFileSync(file, "utf8")) as Live) : undefined;
const WAIT = { timeout: 20_000 };
const LONG = 90_000;

let browser: Browser;
let context: BrowserContext | undefined;
beforeAll(async () => {
  if (live) browser = await chromium.launch();
});
afterEach(async () => {
  await context?.close();
  context = undefined;
});
afterAll(() => browser?.close());

const at = (path: string): string => `${live?.origin ?? ""}${path}`;
const local = (id: string): string => id.split(":").at(-1) ?? "";

async function rest(method: string, path: string, body?: unknown, more: Record<string, string> = {}): Promise<any> {
  const response = await fetch(at(path), {
    method,
    headers: { authorization: `Bearer ${live?.hub.access_token ?? ""}`, "content-type": "application/json", ...more },
    ...(body === undefined ? {} : { body: typeof body === "string" ? body : JSON.stringify(body) }),
  });
  const text = await response.text();
  expect(response.ok, `${method} ${path}: ${text}`).toBe(true);
  return response.headers.get("content-type")?.includes("json") ? JSON.parse(text) : text;
}
const key = (): Record<string, string> => ({ "idempotency-key": `"${randomUUID()}"` });
async function upload(text: string): Promise<string> {
  const more = { "content-type": "text/plain", "upload-complete": "?1", "upload-length": String(Buffer.byteLength(text)) };
  return (await rest("POST", "/api/v1/uploads", text, more)).blake3 as string;
}

interface Note {
  readonly book: string;
  readonly id: string;
  readonly path: string;
}
/** A notebook of its own with the note "List". */
async function note(text: string): Promise<Note> {
  const { items } = await rest("GET", "/api/files/v1/spaces");
  const book = (await rest("POST", "/api/files/v1/folders", { parent: items[0].root, name: `Book ${randomUUID().slice(0, 8)}` })).id as string;
  await rest("POST", "/api/files/v1/notebooks", { folder: book });
  const made = await rest("POST", "/api/files/v1/files", { parent: book, name: "List.md", blob: await upload(text), media_type: "text/markdown" }, key());
  return { book, id: made.id as string, path: `/app/notes/book/${book}/note/${made.id as string}` };
}
const textOf = (one: Note): Promise<string> => rest("GET", `/api/files/v1/files/${local(one.id)}/content`) as Promise<string>;
/** Every text in the notebook, sorted. */
async function texts({ book }: Note): Promise<string[]> {
  const { items } = await rest("GET", `/api/files/v1/notebooks/${local(book)}/notes`);
  return (await Promise.all((items as { id: string }[]).map((one) => textOf({ book, id: one.id, path: "" })))).sort();
}
/** Somebody else changes the note. */
async function elsewhere(one: Note, text: string): Promise<void> {
  const now = await fetch(at(`/api/files/v1/files/${local(one.id)}/content`), {
    headers: { authorization: `Bearer ${live?.hub.access_token ?? ""}` },
  });
  await now.arrayBuffer();
  const body = { blob: await upload(text), media_type: "text/markdown" };
  await rest("PUT", `/api/files/v1/files/${local(one.id)}/content`, body, { ...key(), "if-match": now.headers.get("etag") ?? "" });
}

async function signIn(person: Person | undefined): Promise<void> {
  const url = at("/").replace("http:", "https:");
  await context?.clearCookies();
  await context?.addCookies(Object.entries(person?.cookies ?? {}).map(([name, value]) => ({ name, value, url, secure: true })));
}
async function start(): Promise<void> {
  context = await browser.newContext({ viewport: { width: 1200, height: 760 }, serviceWorkers: "block" });
  await signIn(live);
}
async function open(path: string): Promise<Page> {
  if (!context) throw new Error("no browser");
  const page = await context.newPage();
  // The browser asks before a page with unsaved text goes. The person goes all the same.
  page.on("dialog", (question) => void question.accept());
  await page.goto(at(path));
  return page;
}
const area = (page: Page) => page.getByRole("textbox", { name: "Text of List" });
/** How many texts are on the device, and that none of them can be read there. */
async function kept(page: Page, secret: string): Promise<number> {
  const rows = await page.evaluate(async () => {
    const db = await new Promise<IDBDatabase>((done) => {
      const request = indexedDB.open("stube-notes");
      request.onsuccess = () => {
        done(request.result);
      };
    });
    const all = await new Promise<Record<string, unknown>[]>((done) => {
      const request = db.transaction("texts").objectStore("texts").getAll();
      request.onsuccess = () => {
        done(request.result as Record<string, unknown>[]);
      };
    });
    db.close();
    return all.map((row) => {
      const bytes = new TextDecoder("latin1").decode(row["data"] as ArrayBuffer);
      return JSON.stringify({ ...row, data: bytes });
    });
  });
  expect(rows.join()).not.toContain(secret);
  return rows.length;
}
async function typeOffline(page: Page, text: string): Promise<void> {
  await area(page).waitFor(WAIT);
  await context?.setOffline(true);
  await area(page).fill(text);
  await page.keyboard.press("Control+s");
  await page.getByText("Not saved: no connection").first().waitFor(WAIT);
  await expect.poll(() => kept(page, text), WAIT).toBeGreaterThan(0);
}

it.skipIf(!live).each(["reload", "close"] as const)(
  "text_typed_offline_outlives_the_page: %s",
  async (how) => {
    const list = await note("Milk");
    await start();
    let page = await open(list.path);
    await typeOffline(page, "Milk and eggs");
    if (how === "reload") await page.reload().catch(() => undefined);
    else await page.close();
    expect(await textOf(list)).toBe("Milk");

    await context?.setOffline(false);
    if (how === "reload") await page.goto(at(list.path));
    else page = await open(list.path);
    await area(page).getByText("Milk and eggs").waitFor(WAIT);
    await expect.poll(() => textOf(list), WAIT).toBe("Milk and eggs");
    await expect.poll(() => kept(page, "Milk"), WAIT).toBe(0);
    expect(await texts(list)).toEqual(["Milk and eggs"]);
  },
  LONG,
);

it.skipIf(!live)("a_lost_answer_is_settled_before_newer_text", async () => {
  const list = await note("Milk");
  await start();
  const page = await open(list.path);
  await area(page).waitFor(WAIT);
  // The save arrives, and its answer does not.
  const keys: (string | undefined)[] = [];
  let lose = true;
  await context?.route("**/content", async (route) => {
    if (route.request().method() !== "PUT") return route.fallback();
    keys.push(route.request().headers()["idempotency-key"]);
    if (!lose) return route.fallback();
    if (keys.length === 1) await route.fetch();
    return route.abort();
  });
  await area(page).fill("Milk and eggs");
  await page.keyboard.press("Control+s");
  await page.getByText("Not saved: no connection").first().waitFor(WAIT);
  await area(page).fill("Milk, eggs and tea");
  await page.waitForTimeout(600);
  await page.close();
  expect(await textOf(list)).toBe("Milk and eggs");

  lose = false;
  const sent = keys.length;
  const next = await open(list.path);
  await expect.poll(() => textOf(list), WAIT).toBe("Milk, eggs and tea");
  expect(keys[sent]).toBe(keys[0]);
  await expect.poll(() => kept(next, "Milk"), WAIT).toBe(0);
  expect(await texts(list)).toEqual(["Milk, eggs and tea"]);
}, LONG);

it.skipIf(!live)("two_tabs_lose_nothing", async () => {
  const list = await note("Milk");
  await start();
  const [one, two] = [await open(list.path), await open(list.path)];
  await area(two).waitFor(WAIT);
  await typeOffline(one, "Milk from the farm");
  await area(two).fill("Milk from the shop");
  await expect.poll(() => kept(two, "Milk"), WAIT).toBe(2);
  await one.close();
  await two.close();

  await context?.setOffline(false);
  const page = await open(list.path);
  await expect.poll(() => kept(page, "Milk"), WAIT).toBe(0);
  expect(await texts(list)).toEqual(["Milk from the farm", "Milk from the shop"]);
}, LONG);

it.skipIf(!live)("a_change_by_somebody_else_is_kept", async () => {
  const list = await note("Milk\n\nBread\n\nTea");
  await start();
  const page = await open(list.path);
  await typeOffline(page, "Milk and eggs\n\nBread\n\nTea");
  await page.close();
  await elsewhere(list, "Milk\n\nBread\n\nGreen tea");

  await context?.setOffline(false);
  const next = await open(list.path);
  await expect.poll(() => textOf(list), WAIT).toBe("Milk and eggs\n\nBread\n\nGreen tea");
  await expect.poll(() => kept(next, "Milk"), WAIT).toBe(0);
  expect(await texts(list)).toHaveLength(1);
}, LONG);

it.skipIf(!live)("another_person_in_the_same_browser_sees_nothing", async () => {
  const list = await note("Milk");
  await start();
  const page = await open(list.path);
  await typeOffline(page, "Milk and a surprise");
  await page.close();
  await context?.setOffline(false);

  await signIn(live?.other);
  const asked: string[] = [];
  context?.on("request", (request) => asked.push(request.url()));
  const theirs = await open("/app/notes");
  await theirs.getByRole("button", { name: "New note" }).waitFor(WAIT);
  await theirs.waitForTimeout(1500);
  expect(await theirs.locator("body").innerText()).not.toMatch(/surprise|not saved|unsaved/i);
  expect(asked.filter((url) => url.includes(local(list.id)))).toEqual([]);
  expect(await kept(theirs, "surprise")).toBe(1);
  await theirs.close();
  expect(await textOf(list)).toBe("Milk");

  await signIn(live);
  const back = await open("/app/notes");
  await expect.poll(() => textOf(list), WAIT).toBe("Milk and a surprise");
  await expect.poll(() => kept(back, "Milk"), WAIT).toBe(0);
}, LONG);

/** Starts a new note in the notebook of `list`. */
async function begin(list: Note): Promise<Page> {
  const page = await open(`/app/notes/book/${list.book}`);
  await page.getByRole("button", { name: "New note" }).click(WAIT);
  await page.getByRole("textbox", { name: "Text of the new note" }).waitFor(WAIT);
  return page;
}

it.skipIf(!live)("a_new_note_typed_offline_is_made_later", async () => {
  const list = await note("Milk");
  await start();
  const page = await begin(list);
  await context?.setOffline(true);
  await page.getByRole("textbox", { name: "Text of the new note" }).fill("Rain and wind");
  await expect.poll(() => kept(page, "Rain"), WAIT).toBe(1);
  await page.close();
  expect(await texts(list)).toEqual(["Milk"]);

  await context?.setOffline(false);
  const next = await open("/app/notes");
  await expect.poll(() => kept(next, "Rain"), WAIT).toBe(0);
  expect(await texts(list)).toEqual(["Milk", "Rain and wind"]);
}, LONG);

it.skipIf(!live)("a_new_note_with_a_lost_answer_is_made_once", async () => {
  const list = await note("Milk");
  await start();
  const page = await begin(list);
  let lose = true;
  const keys: (string | undefined)[] = [];
  await context?.route("**/api/files/v1/files", async (route) => {
    if (route.request().method() !== "POST") return route.fallback();
    keys.push(route.request().headers()["idempotency-key"]);
    if (!lose) return route.fallback();
    if (keys.length === 1) await route.fetch();
    return route.abort();
  });
  const area = page.getByRole("textbox", { name: /^Text of/ });
  await area.fill("Rain");
  await page.keyboard.press("Control+s");
  await expect.poll(() => texts(list), WAIT).toEqual(["Milk", "Rain"]);
  await area.fill("Rain and wind");
  await page.waitForTimeout(600);
  await page.close();

  lose = false;
  const sent = keys.length;
  const next = await open("/app/notes");
  await expect.poll(() => kept(next, "Rain"), WAIT).toBe(0);
  expect(await texts(list)).toEqual(["Milk", "Rain and wind"]);
  expect(keys[sent]).toBe(keys[0]);
}, LONG);

it.skipIf(!live)("the_words_of_a_deleted_note_become_a_new_one", async () => {
  const list = await note("Milk");
  await start();
  const page = await open(list.path);
  await typeOffline(page, "Milk and eggs");
  await page.close();
  await rest("DELETE", `/api/files/v1/nodes/${local(list.id)}`, undefined, key());
  expect(await texts(list)).toEqual([]);

  await context?.setOffline(false);
  const next = await open(`/app/notes/book/${list.book}`);
  await next.getByRole("button", { name: "Show my text" }).click(WAIT);
  const dialog = next.getByRole("dialog");
  await dialog.getByRole("region", { name: "Your text" }).getByText("Milk and eggs").waitFor(WAIT);
  expect(await texts(list)).toEqual([]);
  expect(await kept(next, "Milk")).toBe(1);

  const { name } = await rest("GET", `/api/files/v1/nodes/${local(list.book)}`);
  await dialog.getByLabel("Notebook for the new note").click();
  await next.getByRole("option", { name }).click();
  await dialog.getByRole("button", { name: "Save as a new note" }).click();
  await expect.poll(() => kept(next, "Milk"), WAIT).toBe(0);
  expect(await texts(list)).toEqual(["Milk and eggs"]);
}, LONG);
