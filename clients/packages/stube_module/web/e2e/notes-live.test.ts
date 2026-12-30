import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";
import { type Answer, type Api, type Backend, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";

/**
 * Notes with the API, an assistant, the desktop and the page Hub loads, on a real server: one
 * person on all four, and what a second person sees. Runs under `scripts/live-server.py` with
 * `STUBE_LIVE_HOST=localhost` and `STUBE_LIVE_MEMBERS=2`, and is skipped without it.
 */
interface Person {
  readonly session: { readonly account_id: string };
  readonly cookies: Record<string, string>;
  readonly hub: { readonly access_token: string };
  readonly agent: { readonly access_token: string };
}
interface Live extends Person {
  readonly origin: string;
  readonly other: Person;
}
const file = process.env["STUBE_LIVE"];
const live = file ? (JSON.parse(readFileSync(file, "utf8")) as Live) : undefined;
const FILES = "/api/files/v1";
const WAIT = 40_000;

let browser: Browser;
let backend: Backend | undefined;
beforeAll(async () => {
  if (live) browser = await chromium.launch();
});
afterAll(async () => {
  await backend?.close();
  await browser?.close();
});

const at = (path: string): string => `${live?.origin ?? ""}${path}`;
const local = (id: string): string => id.split(":").at(-1) ?? "";

/** The API with Hub's token. */
const send = (person: Person | undefined, method: string, path: string, body?: unknown): Promise<Response> =>
  fetch(at(path.startsWith("/api/") ? path : FILES + path), {
    method,
    headers: { authorization: `Bearer ${person?.hub.access_token ?? ""}`, "content-type": "application/json" },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });

async function rest(method: string, path: string, body?: unknown, person: Person | undefined = live): Promise<any> {
  const response = await send(person, method, path, body);
  const text = await response.text();
  expect(response.ok, `${method} ${path}: ${text}`).toBe(true);
  return response.headers.get("content-type")?.includes("json") ? JSON.parse(text) : text;
}

/** A tool call of the assistant. Returns the result as it came. */
async function call(name: string, params: Record<string, unknown>, person: Person | undefined = live): Promise<any> {
  const response = await fetch(at("/mcp"), {
    method: "POST",
    headers: {
      authorization: `Bearer ${person?.agent.access_token ?? ""}`,
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": "2026-07-28",
      "mcp-method": "tools/call",
      "mcp-name": name,
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: {
        ...params,
        name,
        _meta: {
          "io.modelcontextprotocol/protocolVersion": "2026-07-28",
          "io.modelcontextprotocol/clientCapabilities": { elicitation: { form: {} } },
        },
      },
    }),
  });
  const text = await response.text();
  const data = text.startsWith("{") ? text : (/^data: ?(\{.*)$/m.exec(text)?.[1] ?? "{}");
  const { result } = JSON.parse(data) as { result?: any };
  expect(result, text).toBeDefined();
  return result;
}

async function tool(name: string, args: Record<string, unknown>, person: Person | undefined = live): Promise<any> {
  const result = await call(name, { arguments: args }, person);
  expect(result.isError ?? false, JSON.stringify(result)).toBe(false);
  return result.structuredContent;
}

/** Passes what Hub's page asks to the real server, with Hub's token as the app does. */
const forward = (person: Person | undefined): Api => ({ method, path, body, headers }) => {
  if (!path.startsWith("/api/")) return undefined;
  const answer: Answer = {};
  const sent: Record<string, string> = { authorization: `Bearer ${person?.hub.access_token ?? ""}` };
  for (const [name, value] of Object.entries(headers))
    if (typeof value === "string" && /^(accept|content-type|idempotency-key|if-.*|range|upload-.*)$/.test(name)) sent[name] = value;
  const pass = async (): Promise<void> => {
    const response = await fetch(at(path), { method, headers: sent, ...(body ? { body } : {}) });
    answer.status = response.status;
    answer.body = await response.text();
    answer.type = response.headers.get("content-type") ?? "text/plain";
    const headers = [...response.headers].filter(([name]) => /^(etag|location|upload-.*|cache-control|retry-after)$/.test(name));
    answer.headers = Object.fromEntries(headers.map(([name, value]) => [name, value.replace(live?.origin ?? "", "")]));
  };
  answer.until = pass();
  return answer;
};

/** The desktop, signed in as the same person. */
async function openDesktop(path: string, person: Person | undefined = live): Promise<Page> {
  const context = await browser.newContext({ viewport: { width: 1200, height: 760 } });
  const url = (live?.origin ?? "").replace("http:", "https:");
  const cookies = Object.entries(person?.cookies ?? {});
  await context.addCookies(cookies.map(([name, value]) => ({ name, value, url, secure: true })));
  const page = await context.newPage();
  await page.goto(at(path));
  return page;
}

it.skipIf(!live)("one_notebook_on_every_surface", async () => {
  // The API makes the notebook, and the assistant writes into it.
  const spaces = await rest("GET", "/spaces");
  const book = (await rest("POST", "/folders", { parent: spaces.items[0].root, name: "Allotment" })).id as string;
  await rest("POST", "/notebooks", { folder: book });
  const write = async (name: string, content: string): Promise<string> =>
    (await tool("files_write", { parent: book, name, content, idempotency_key: randomUUID() })).id as string;
  const beans = await write("Beans.md", "Sow in May. #spring");
  const start = await write("Start.md", "See [[Beans]].");

  // The desktop follows the link, sees where it came from and changes the note.
  const desk = await openDesktop(`/app/notes/book/${book}`);
  await desk.getByRole("treeitem", { name: "Start" }).click();
  await desk.getByRole("textbox", { name: "Text of Start" }).getByText("Beans").click();
  await desk.getByRole("button", { name: "Open Beans" }).click();
  await desk.getByText("Sow in May.").waitFor();
  await desk.getByRole("region", { name: "Linked from" }).getByRole("link", { name: "Start" }).waitFor();
  await desk.getByRole("textbox", { name: "Text of Beans" }).fill("Sow in June. #spring");
  await desk.keyboard.press("Control+s");
  await desk.getByText("Saved", { exact: true }).waitFor();

  // The assistant reads that change. It renames the note after the person agreed.
  expect((await tool("files_read", { id: beans })).content).toBe("Sow in June. #spring");
  const args = { id: beans, name: "Runner beans", idempotency_key: randomUUID() };
  const asked = await call("files_rename_note", { arguments: args });
  expect(asked.resultType).toBe("input_required");
  expect(asked.inputRequests.confirm.params.message).toContain("Beans.md");
  expect(await rest("GET", `/files/${local(start)}/content`)).toBe("See [[Beans]].");
  const done = await call("files_rename_note", {
    arguments: args,
    requestState: asked.requestState,
    inputResponses: { confirm: { action: "accept", content: { confirm: true } } },
  });
  expect(done.structuredContent).toMatchObject({ changed: 1, not_changed: 0, links_checked: true });

  // The page in Hub shows the new name and the new link, and changes the other note.
  backend = await startBackend({ hostPage: filesHostPage({ app: "notes", route: `/book/${book}` }), api: forward(live) });
  const { page: hub, errors } = await openFilesHost(browser, backend, { width: 390, height: 760, hasTouch: true });
  await hub.getByRole("treeitem", { name: "Runner beans" }).waitFor();
  await hub.getByRole("treeitem", { name: "Start" }).tap();
  await hub.getByRole("textbox", { name: "Text of Start" }).getByText("Runner beans").waitFor();
  await hub.getByRole("textbox", { name: "Text of Start" }).fill("First [[Runner beans]], then rest.");
  await hub.keyboard.press("Control+s");
  await hub.getByText("Saved", { exact: true }).waitFor();
  expect(errors).toEqual([]);

  // Everybody sees the same: the API, the assistant and the desktop that stayed open.
  expect(await rest("GET", `/files/${local(start)}/content`)).toBe("First [[Runner beans]], then rest.");
  const links = await rest("GET", `/files/${local(beans)}/note-links`);
  expect(await tool("files_note_links", { id: beans })).toEqual(links);
  await desk.getByRole("treeitem", { name: "Runner beans" }).waitFor({ timeout: WAIT });
  await desk.getByRole("treeitem", { name: "Start" }).click();
  await desk.getByText("then rest.").waitFor();
}, 120_000);

it.skipIf(!live)("a_note_moves_and_comes_back_on_every_surface", async () => {
  const home = (await rest("GET", "/spaces")).items[0].root as string;
  const folder = async (parent: string, name: string): Promise<string> => (await rest("POST", "/folders", { parent, name })).id as string;
  const book = await folder(home, "Kitchen");
  const baking = await folder(book, "Baking");
  await rest("POST", "/notebooks", { folder: book });
  const write = async (name: string, content: string): Promise<string> =>
    (await tool("files_write", { parent: book, name, content, idempotency_key: randomUUID() })).id as string;
  const bread = await write("Bread.md", "Rye, see [yeast](Yeast.md).");
  await write("Yeast.md", "Dry");
  const plan = await write("Plan.md", "Bake [the bread](Bread.md) and [[Bread]].");
  const texts = (): Promise<string[]> => Promise.all([bread, plan].map((id) => rest("GET", `/files/${local(id)}/content`) as Promise<string>));
  const before = await texts();
  const after = ["Rye, see [yeast](../Yeast.md).", "Bake [the bread](Baking/Bread.md) and [[Bread]]."];

  // On the desktop and in Hub, the person moves the note and takes it back.
  const desk = await openDesktop(`/app/notes/book/${book}/note/${bread}`);
  const pages = await startBackend({ hostPage: filesHostPage({ app: "notes", route: `/book/${book}/note/${bread}` }), api: forward(live) });
  try {
    const { page: hub, errors } = await openFilesHost(browser, pages, { width: 390, height: 760, hasTouch: true });
    for (const page of [desk, hub]) {
      await page.getByRole("button", { name: "More" }).click();
      await page.getByRole("menuitem", { name: "Move" }).click();
      await page.getByRole("combobox", { name: "Folder" }).click();
      await page.getByRole("option", { name: "Baking" }).click();
      await page.getByText("Links in 2 notes will change, so that they still work.").waitFor();
      expect(await texts()).toEqual(before);
      await page.getByRole("button", { name: "Move", exact: true }).click();
      await page.getByText("Bread is in Baking now.").waitFor();
      expect(await texts()).toEqual(after);
      await page.getByRole("button", { name: "Undo" }).click();
      await page.getByRole("button", { name: "Undo" }).waitFor({ state: "detached" });
      expect(await texts()).toEqual(before);
    }
    expect(errors).toEqual([]);
  } finally {
    await pages.close();
  }

  // The assistant asks the person each time, and says when it takes a move back.
  const agreed = async (more: Record<string, unknown>, words: string): Promise<any> => {
    const args = { id: bread, idempotency_key: randomUUID(), ...more };
    const asked = await call("files_move_note", { arguments: args });
    expect(asked.resultType).toBe("input_required");
    expect(asked.inputRequests.confirm.params.message).toContain(words);
    const done = await call("files_move_note", {
      arguments: args,
      requestState: asked.requestState,
      inputResponses: { confirm: { action: "accept", content: { confirm: true } } },
    });
    return done.structuredContent;
  };
  const moved = await agreed({ parent: baking }, "This note, and links in it and in other notes");
  expect(moved).toMatchObject({ changed: 2, not_changed: 0, links_checked: true });
  expect(await texts()).toEqual(after);
  await agreed({ parent: book, undo: moved.changes }, "Take a move back");
  expect(await texts()).toEqual(before);
}, 120_000);

/** Every item in the folder: its path, ID, version and text. */
async function copyOf(folder: string, path = ""): Promise<string[]> {
  const all: string[] = [];
  for (const item of (await rest("GET", `/folders/${local(folder)}/children`)).items) {
    const name = `${path}/${item.name as string}`;
    if (item.kind === "folder") all.push(`${name} ${item.id as string}`, ...(await copyOf(item.id, name)));
    else all.push(`${name} ${item.id as string} ${item.version as string} ${await rest("GET", `/files/${local(item.id)}/content`)}`);
  }
  return all.sort();
}

it.skipIf(!live?.other)("another_member_sees_only_the_shared_notebook", async () => {
  const robin = live?.other;
  const names = (items: { name: string }[]): string[] => items.map((item) => item.name).sort();
  /** The IDs of the files the person finds, in search and with their assistant. */
  const found = async (word: string, person: Person | undefined): Promise<string[]> => {
    const seen = await rest("GET", `/api/v1/search?type=files/file&mode=lexical&query=${word}`, undefined, person);
    const told = await tool("core_search", { query: word, type: ["files/file"], mode: "lexical" }, person);
    const ids = (text: string, among: string[]): string[] => among.filter((id) => text.includes(id));
    const all = [beans, start, monday];
    expect(ids(JSON.stringify(told), all)).toEqual(ids(JSON.stringify(seen), all));
    return ids(JSON.stringify(seen), all);
  };

  // An ordinary folder with a file of another program, and a private one that links into it.
  const home = (await rest("GET", "/spaces")).items[0].root as string;
  const folder = async (parent: string, name: string): Promise<string> => (await rest("POST", "/folders", { parent, name })).id as string;
  const write = async (parent: string, name: string, content: string): Promise<string> =>
    (await tool("files_write", { parent, name, content, idempotency_key: randomUUID() })).id as string;
  const garden = await folder(home, "Garden");
  const beds = await folder(garden, "Beds");
  await write(await folder(garden, ".settings"), "app.json", '{"theme": "dark"}');
  const beans = await write(beds, "Broad beans.md", "Sow next to the horseradish. #spring\r\n");
  const start = await write(garden, "Plan.md", "---\ntags: [plan]\n---\nSee [[Broad beans]].  \n");
  const diary = await folder(home, "Diary");
  const monday = await write(diary, "Monday.md", "Horseradish! [[Broad beans]] #secret");
  const before = await copyOf(garden);
  expect(before).toHaveLength(5);

  // Both become notebooks, and Robin may view one.
  await rest("POST", "/notebooks", { folder: garden });
  await rest("POST", "/notebooks", { folder: diary });
  const share = await rest("POST", "/api/v1/shares", {
    object: garden, subject: robin?.session.account_id, role: "viewer",
  });
  await expect.poll(() => found("horseradish", live), { timeout: WAIT }).toEqual([beans, monday]);

  // With the API and an assistant: the notebook, search, "linked from" and tags.
  const books = await rest("GET", "/notebooks", undefined, robin);
  expect(names(books.items)).toEqual(["Garden"]);
  expect(names((await tool("files_list_notebooks", {}, robin)).items)).toEqual(["Garden"]);
  await expect.poll(() => found("horseradish", robin), { timeout: WAIT }).toEqual([beans]);
  const links = `/files/${local(beans)}/note-links`;
  await expect.poll(async () => names((await rest("GET", links, undefined, robin)).linked_from), { timeout: WAIT }).toEqual(["Plan.md"]);
  expect(names((await tool("files_note_links", { id: beans }, robin)).linked_from)).toEqual(["Plan.md"]);
  expect(JSON.stringify(await rest("GET", `/notebooks/${local(garden)}/tags`, undefined, robin))).not.toContain("secret");
  for (const path of [`/notebooks/${local(diary)}/notes`, `/files/${local(monday)}/content`, `/files/${local(monday)}/note-links`])
    expect((await send(robin, "GET", path)).status, path).toBe(404);

  // On the desktop and in Hub: the same notebook and the same single note that links here.
  const desk = await openDesktop(`/app/notes/book/${garden}`, robin);
  const robins = await startBackend({ hostPage: filesHostPage({ app: "notes", route: `/book/${garden}` }), api: forward(robin) });
  try {
    const { page: hub, errors } = await openFilesHost(browser, robins, { width: 390, height: 760, hasTouch: true });
    for (const page of [desk, hub]) {
      await page.getByRole("button", { name: "Garden" }).click();
      await page.getByRole("menu").waitFor();
      expect(await page.getByRole("menu").innerText()).not.toContain("Diary");
      await page.keyboard.press("Escape");
      // Both notebooks hold the word. The private one leaves no match and no hint.
      await page.getByRole("button", { name: "Open a note" }).click();
      const box = page.getByRole("dialog", { name: "Open a note" });
      await box.getByRole("combobox").fill("horseradish");
      await box.getByRole("group", { name: "In the text" }).getByRole("option", { name: "Broad beans" }).waitFor();
      expect(await box.getByRole("option").count()).toBe(1);
      expect(await box.getByRole("status").innerText()).toBe("");
      await page.keyboard.press("Escape");
      await box.waitFor({ state: "hidden" });
      await page.getByRole("treeitem", { name: "Plan" }).click();
      await page.getByRole("link", { name: "Broad beans" }).click();
      await page.getByText("Sow next to the horseradish.").waitFor();
      const from = page.getByRole("region", { name: "Linked from" });
      await from.getByRole("link", { name: "Plan" }).waitFor();
      expect(await from.innerText()).not.toContain("Monday");
      expect(await page.getByRole("textbox").count()).toBe(0);
    }
    const shots = process.env["NOTES_SHOTS"];
    if (shots) {
      await desk.screenshot({ path: `${shots}/robin-desktop.png` });
      await hub.screenshot({ path: `${shots}/robin-hub.png` });
    }

    // Access ends: only the empty notebook that Robin got on the first visit is left.
    await rest("DELETE", `/api/v1/shares/${share.id as string}`);
    const left = (await rest("GET", "/notebooks", undefined, robin)).items;
    expect(left).toEqual([expect.objectContaining({ name: "Notes", own: true })]);
    expect(await found("horseradish", robin)).toEqual([]);
    for (const path of [`/notebooks/${local(garden)}/notes`, `/files/${local(beans)}/content`, links])
      expect((await send(robin, "GET", path)).status, path).toBe(404);
    expect((await call("files_note_links", { arguments: { id: beans } }, robin)).isError).toBe(true);
    for (const page of [desk, hub]) {
      await page.reload();
      await page.getByRole("button", { name: /^Note(s|books)$/ }).first().waitFor();
      expect(await page.locator("body").innerText()).not.toMatch(/Garden|horseradish|Broad beans/);
    }
    if (shots) await desk.screenshot({ path: `${shots}/robin-after.png` });
    expect(errors).toEqual([]);
  } finally {
    await robins.close();
  }

  // Taken out of Notes, the folder is as it was.
  await rest("DELETE", `/notebooks/${local(garden)}`);
  expect(await copyOf(garden)).toEqual(before);
}, 180_000);
