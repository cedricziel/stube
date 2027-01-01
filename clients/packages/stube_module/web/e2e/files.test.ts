import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, type Browser, type Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { type Api, type Backend, CSRF_TOKEN, FILES_DIST, SESSION, SHELL_DIST, startBackend } from "./backend.ts";
import { filesHostPage, openFilesHost } from "./files-host.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const id = (kind: string, n: number): string =>
  `stube:files:${kind}:0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;
const HOME = id("folder", 1);
const REPORTS = id("folder", 2);
const REPORT = id("file", 3);
const NOTES = id("file", 4);
const PHOTO = id("file", 5);
/** In the listing, but the household no longer sees it: the app's lookup does not find it. */
const REMOVED = id("file", 6);

const PIXEL = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);
const NOTES_TEXT = "Remember the milk.";

/** Files' REST paths take a node's local UUID, not its global id. */
const local = (globalId: string): string => globalId.split(":").at(-1)!;

const node = (nodeId: string, name: string, extra: Record<string, unknown> = {}) => ({
  id: nodeId,
  kind: nodeId.includes(":folder:") ? "folder" : "file",
  name,
  size: nodeId.includes(":folder:") ? null : 52_428,
  media_type: nodeId.includes(":folder:") ? null : "application/pdf",
  modified_at: "2026-11-30T10:00:00Z",
  modified_by: "stube:core:account:0190c1c2-0000-7000-8000-000000000001",
  version: 1,
  origin: "managed",
  blake3: null,
  available: true,
  ...extra,
});

const created: ReturnType<typeof node>[] = [];
const inHome = () => [
  node(REPORTS, "Reports"),
  node(REPORT, "Quarterly report.pdf"),
  node(REMOVED, "Removed.txt", { media_type: "text/plain" }),
  ...created,
];
/** The size of each chunk the server received of the current upload. */
const uploaded: number[] = [];
let lastChunk = "";

/** Synthetic household data in the shapes the Files spec describes. */
const api: Api = ({ method, path, body, headers }) => {
  const { pathname } = new URL(path, "http://stube.test");
  if (pathname === "/api/files/v1/spaces")
    return { body: { items: [{ id: "sp_home", kind: "home", name: null, root: HOME, state: "s1" }] } };
  if (pathname === `/api/files/v1/nodes/${local(HOME)}`) return { body: node(HOME, "Home") };
  if (pathname.endsWith("/path")) return { body: { items: [] } };
  if (pathname === `/api/files/v1/folders/${local(HOME)}/children/placed`) {
    const ids = new URL(path, "http://stube.test").searchParams.get("ids")?.split(",");
    const children = inHome();
    return {
      body: {
        items: children.flatMap((child, i) =>
          ids?.includes(local(child.id)) ? [{ ...child, previous: children[i - 1]?.id ?? null }] : [],
        ),
      },
    };
  }
  if (pathname === `/api/files/v1/folders/${local(HOME)}/children`)
    return {
      body: {
        items: inHome(),
        next_cursor: null,
        state: "s1",
      },
    };
  if (pathname === `/api/files/v1/folders/${local(REPORTS)}/children`)
    return {
      body: {
        items: [
          node(NOTES, "notes.txt", { media_type: "text/plain", size: NOTES_TEXT.length }),
          node(PHOTO, "photo.png", { media_type: "image/png", size: PIXEL.length }),
        ],
        next_cursor: null,
        state: "s1",
      },
    };
  if (pathname === `/api/files/v1/nodes/${local(REPORTS)}`) return { body: node(REPORTS, "Reports") };
  if (pathname === `/api/files/v1/nodes/${local(NOTES)}`)
    return { body: node(NOTES, "notes.txt", { media_type: "text/plain", size: NOTES_TEXT.length }) };
  if (pathname === `/api/files/v1/nodes/${local(PHOTO)}`)
    return { body: node(PHOTO, "photo.png", { media_type: "image/png", size: PIXEL.length }) };
  if (pathname === `/api/files/v1/files/${local(NOTES)}/content`)
    return { body: NOTES_TEXT, type: "text/plain; charset=utf-8" };
  if (pathname === `/api/files/v1/files/${local(PHOTO)}/content`) return { body: PIXEL, type: "image/png" };
  if (method === "POST" && pathname === "/api/files/v1/folders") {
    const { name } = JSON.parse(body) as { name: string };
    const folder = node(id("folder", 10 + created.length), name);
    created.push(folder);
    return { status: 201, body: folder };
  }
  // Resumable uploads (spec `resumable-uploads`): each chunk is ASCII, so its length is its size.
  if (method === "POST" && pathname === "/api/v1/uploads") {
    uploaded.length = 0;
    return { status: 201, headers: { location: "/api/v1/uploads/u1" } };
  }
  if (method === "PATCH" && pathname === "/api/v1/uploads/u1") {
    const offset = Number(headers["upload-offset"]);
    uploaded.push(body.length);
    lastChunk = body;
    if (headers["upload-complete"] === "?1") return { status: 201, body: { blake3: "00".repeat(32) } };
    return { status: 204, headers: { "upload-offset": String(offset + body.length) } };
  }
  if (method === "POST" && pathname === "/api/files/v1/files") return { status: 201, body: {} };
  if (pathname === "/api/v1/settings/files") return { body: { account: {} } };
  if (method === "GET" && pathname.startsWith("/api/")) return { body: { items: [], next_cursor: null } };
  return undefined;
};

type Posted = { id: number; method: string; args: Record<string, unknown> };

let browser: Browser;
let backend: Backend;
let page: Page;
const posted: Posted[] = [];
const violations: string[] = [];
const warnings: string[] = [];
const errors: string[] = [];

/** The page `HostPage.render` builds for the real shell import map and the real Files bundle. */
function hostPage(): string {
  const importMap = (JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as { imports: Record<string, string> }).imports;
  const bundle = JSON.parse(readFileSync(join(FILES_DIST, "stube-bundle.json"), "utf8")) as {
    contract: string;
    entry: string;
    css: string[];
  };
  const at = (file: string): string => `/ui/modules/files/${file}`;
  return renderHostPage({
    bridge: hostScript(),
    importMap,
    config: {
      contractVersion: "1.3.0",
      module: { id: "files", version: "0.1.0" },
      bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
      route: "/",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
}

// What the app still answers `unavailable` (24.3); `toast`, `progress` and `objects.open` are the app's.
const UNAVAILABLE = new Set(["events.subscribe", "objects.resolve", "dnd.offer"]);

/**
 * The objects the household sees, with what the app's lookup says about them
 * (`POST /objects/resolve`); `REMOVED` is missing on purpose.
 */
const VISIBLE = new Set([REPORT, NOTES, PHOTO]);
/** The app's route history (`/app/files/...`, module-relative here); back pops it. */
const history: string[] = ["/"];

type Answer = { result: null | { saved: boolean } } | { error: { code: string; message: string } };

/**
 * `ModuleWebViewHost`'s answer to `objects.open` (Dart: `module_web_view_host_test.dart`, group
 * `objects.open`): only the id counts, the object must be visible, Files' own `open_with` handler
 * (`*` + `/*` to `/file/{id}`) shows it, and the step reaches the app's history and the page.
 */
function openObject(args: Record<string, unknown>): Answer {
  const object = args["object"];
  const objectId = typeof object === "string" ? object : (object as { id?: unknown } | null)?.id;
  if (typeof objectId !== "string") return { error: { code: "invalid-argument", message: "no" } };
  if (!VISIBLE.has(objectId)) return { error: { code: "not-found", message: "The object cannot be opened" } };
  const path = `/file/${objectId}`;
  history.push(path);
  void page.evaluate((to) => (window as any).__stubeBridgePush("route", { path: to }), path);
  return { result: null };
}

/** The system back gesture: the app pops its history and tells the module (`routeChanged`). */
async function back(): Promise<void> {
  history.pop();
  const path = history.at(-1)!;
  await page.evaluate((to) => (window as any).__stubeBridgePush("route", { path: to }), path);
}

beforeAll(async () => {
  if (!existsSync(join(SHELL_DIST, "importmap.json")) || !existsSync(join(FILES_DIST, "stube-bundle.json")))
    throw new Error("The shell and the Files bundle are not built: run `make web` first");
  backend = await startBackend({ hostPage: hostPage(), api });
  browser = await chromium.launch();
  page = await browser.newPage();
  page.on("console", (message) => {
    if (message.text().includes("Content Security Policy")) violations.push(message.text());
    if (message.type() === "warning") warnings.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(error.message));
  // The app's `StubeBridge` channel; the Dart side answers a service it lacks as `unavailable`.
  await page.exposeFunction("__stubeOut", (raw: string) => {
    const message = JSON.parse(raw) as Posted;
    posted.push(message);
    // The app opened the module for the synthetic session's account and household.
    const verified =
      message.args["accountId"] === SESSION.account_id && message.args["householdId"] === SESSION.household_id;
    if (message.method === "navigate") {
      const path = message.args["path"] as string;
      if (message.args["replace"] === true) history[history.length - 1] = path;
      else history.push(path);
    }
    const reply: Answer | { result: { verified: true } } = UNAVAILABLE.has(message.method)
      ? { error: { code: "unavailable", message: "no" } }
      : message.method === "objects.save"
        ? { result: { saved: true } }
      : message.method === "objects.open"
        ? openObject(message.args)
        : message.method === "session.verify"
          ? verified
            ? { result: { verified: true } }
            : { error: { code: "session-mismatch", message: "no" } }
          : { result: null };
    void page.evaluate(([reply_id, answer]) => (window as any).__stubeBridgeReply(reply_id, answer), [message.id, reply] as const);
  });
  await page.addInitScript(() => {
    (window as any).StubeBridge = { postMessage: (raw: string) => (window as any).__stubeOut(raw) };
  });
  await page.goto(`${backend.origin}/__host`);
  await page.getByText("Quarterly report.pdf").waitFor();
});

afterAll(async () => {
  await browser?.close();
  await backend?.close();
});

describe("the real Files bundle in the host page", () => {
  it("lists the synthetic folder through the same-origin API", async () => {
    expect(await page.getByText("Reports").first().isVisible()).toBe(true);
    expect(await page.getByText("Quarterly report.pdf").first().isVisible()).toBe(true);
    expect(posted.map((m) => m.method)).toContain("ready");
    expect(posted.filter((m) => m.method === "failed")).toEqual([]);
    expect(errors).toEqual([]);
    const listing = backend.requests.filter((r) => r.path.includes("/children"));
    expect(listing.length).toBeGreaterThan(0);
    for (const request of listing) expect(request.status).toBe(200);
  });

  it("styles Files with the shell's tokens and the bundle's own stylesheet", async () => {
    const loaded = backend.requests.filter((r) => r.path.endsWith(".css")).map((r) => r.path);
    expect(loaded.some((path) => path.startsWith("/assets/"))).toBe(true);
    expect(loaded.some((path) => path.startsWith("/ui/modules/files/"))).toBe(true);
    const font = await page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--font-sans"));
    expect(font.trim()).not.toBe("");
  });

  it("enforces the page's content security policy", async () => {
    expect(violations).toEqual([]);
    const outcome = await page.evaluate(() => {
      const inline = document.createElement("script");
      inline.textContent = "window.__injected = 'inline'";
      document.head.append(inline);
      const external = document.createElement("script");
      external.src = "https://elsewhere.example/x.js";
      document.head.append(external);
      return (window as unknown as { __injected?: string }).__injected ?? null;
    });
    // A bundle's inline script does not run, nor does one from another origin.
    expect(outcome).toBeNull();
    await expect.poll(() => violations.length).toBeGreaterThanOrEqual(2);
  });

  it("sends a mutation that passes the gateway's CSRF rule", async () => {
    await page.getByRole("button", { name: "New folder" }).first().click();
    await page.getByRole("textbox").fill("Invoices");
    await page.keyboard.press("Enter");
    await page.getByText("Invoices").first().waitFor();

    const create = backend.requests.find((r) => r.method === "POST" && r.path === "/api/files/v1/folders")!;
    expect(create.status).toBe(201);
    expect(create.headers["sec-fetch-site"]).toBe("same-origin");
    expect(create.headers["x-stube-csrf"]).toBe(CSRF_TOKEN);
    expect(create.headers["idempotency-key"]).toMatch(/^"[0-9a-f-]{36}"$/);
    expect(JSON.parse(create.body)).toMatchObject({ name: "Invoices" });
  });

  it("a_files_failure_posts_an_error_toast", async () => {
    // The app refuses an object the household no longer sees: Files says so and stays in the folder.
    const before = history.length;
    await page.getByText("Removed.txt").first().dblclick();
    await expect
      .poll(() => posted.filter((m) => m.method === "toast").map((m) => m.args))
      .toContainEqual({ message: "Removed.txt could not be opened.", kind: "error" });
    expect(posted.filter((m) => m.method === "objects.open").at(-1)!.args).toMatchObject({ object: REMOVED });
    expect(history).toHaveLength(before);
    expect(await page.getByText("Quarterly report.pdf").first().isVisible()).toBe(true);
  });

  it("a_files_confirmation_posts_a_toast", async () => {
    await page.getByRole("button", { name: "New folder" }).first().click();
    await page.getByRole("textbox").fill(".archive");
    await page.keyboard.press("Enter");
    await expect
      .poll(() => posted.filter((m) => m.method === "toast").map((m) => m.args))
      .toContainEqual({ message: ".archive was created. Hidden items are not shown here.", kind: "info" });
    // The app accepted both: no toast was refused as unavailable.
    expect(warnings.filter((text) => text.startsWith("toast "))).toEqual([]);
  });

  it("a_files_upload_posts_progress_until_it_ends", async () => {
    // Nine MiB of ASCII is two chunks of Files' queue (it sends 8 MiB at a time).
    const size = 9 * 1024 * 1024;
    // The person picks "Upload files" and the platform's file picker answers.
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Upload" }).first().click();
    await page.getByRole("menuitem", { name: "Upload files" }).click();
    await (await chooser).setFiles({
      name: "holiday.bin",
      mimeType: "application/octet-stream",
      buffer: Buffer.alloc(size, "a"),
    });
    await expect
      .poll(() => posted.filter((m) => m.method === "progress").at(-1)?.args["state"], { timeout: 30_000 })
      .toBeNull();

    const reports = posted.filter((m) => m.method === "progress").map((m) => m.args);
    const states = reports.slice(0, -1).map((args) => args["state"] as { label: string; done: number; total: number });
    expect(reports.every((args) => args["taskId"] === "files-upload")).toBe(true);
    expect(reports.at(-1)).toEqual({ taskId: "files-upload", state: null });
    expect(states.length).toBeGreaterThan(1);
    // Every state is what the app accepts: a label, whole byte counts, `done` within `total`.
    for (const state of states) {
      expect(state.label).toBe("Uploading 1 file");
      expect(Number.isSafeInteger(state.done) && state.done >= 0).toBe(true);
      expect(state).toMatchObject({ total: size });
      expect(state.done).toBeLessThanOrEqual(state.total);
    }
    // The bar moves forward through the first chunk to the whole file, and never back.
    const done = states.map((state) => state.done);
    expect(done[0]).toBe(0);
    expect(done).toContain(8 * 1024 * 1024);
    expect(done.at(-1)).toBe(size);
    expect(done).toEqual([...done].sort((a, b) => a - b));
    expect(uploaded).toEqual([8 * 1024 * 1024, 1024 * 1024]);
    // The app accepted every report: none came back as unavailable.
    expect(warnings.filter((text) => text.startsWith("progress "))).toEqual([]);
    expect(backend.requests.find((r) => r.method === "POST" && r.path === "/api/files/v1/files")?.status).toBe(201);
  });

  it("refuses a mutation without the CSRF token", async () => {
    const status = await page.evaluate(async () => (await fetch("/api/files/v1/folders", { method: "POST", body: "{}" })).status);
    expect(status).toBe(403);
  });

  it("reports navigation to the app as a module-relative route", async () => {
    await page.getByText("Reports").first().dblclick();
    await expect.poll(() => posted.filter((m) => m.method === "navigate").length).toBeGreaterThan(0);
    const path = posted.filter((m) => m.method === "navigate").at(-1)!.args["path"] as string;
    expect(path).toBe(`/folder/${REPORTS}`);
  });

  it("opens_a_text_file_in_the_viewer_and_back_returns_to_its_folder", async () => {
    // The previous test left the page in Reports: the app's history is `/` then the folder.
    expect(history).toEqual(["/", `/folder/${REPORTS}`]);
    await page.getByText("notes.txt").first().dblclick();
    await page.getByText(NOTES_TEXT).waitFor();

    // The page asked with the id and the media type it holds; the app answered with a route.
    expect(posted.filter((m) => m.method === "objects.open").at(-1)!.args).toEqual({
      object: NOTES,
      mime: "text/plain",
      newWindow: false,
    });
    expect(history).toEqual(["/", `/folder/${REPORTS}`, `/file/${NOTES}`]);
    expect(await page.locator(".viewer .name").textContent()).toBe("notes.txt");
    expect(await page.getByText("photo.png").count()).toBe(0);
    const content = backend.requests.filter((r) => r.path.includes(`/files/${local(NOTES)}/content`));
    expect(content.map((r) => [r.method, r.status])).toEqual([["GET", 200]]);

    await back();
    await page.getByText("photo.png").first().waitFor();
    expect(await page.getByText(NOTES_TEXT).count()).toBe(0);
    expect(await page.getByText("notes.txt").first().isVisible()).toBe(true);
    expect(history).toEqual(["/", `/folder/${REPORTS}`]);
  });

  it("opens_an_image_in_the_viewer_and_back_returns_to_its_folder", async () => {
    await page.getByText("photo.png").first().dblclick();
    const image = page.getByRole("img", { name: "photo.png" });
    await image.waitFor();
    await expect.poll(() => image.evaluate((el: HTMLImageElement) => el.complete && el.naturalWidth)).toBe(1);
    expect(history.at(-1)).toBe(`/file/${PHOTO}`);

    await back();
    await page.getByText("notes.txt").first().waitFor();
    expect(await page.getByRole("img", { name: "photo.png" }).count()).toBe(0);
  });

  it("passes only the file id to Hub when Download is tapped", async () => {
    await page.getByText("notes.txt").first().dblclick();
    await page.getByText(NOTES_TEXT).waitFor();
    const start = posted.length;
    const before = backend.requests.filter((r) => r.path.includes("/content")).length;
    await page.getByRole("button", { name: "Download", exact: true }).click();
    await expect.poll(() => posted.slice(start).find((m) => m.method === "toast")?.args["message"]).toBe("Saved notes.txt.");
    expect(posted.slice(start).filter((m) => m.method === "objects.save").map((m) => m.args)).toEqual([{ object: NOTES }]);
    expect(backend.requests.filter((r) => r.path.includes("/content"))).toHaveLength(before);
    await back();
    await page.getByText("photo.png").first().waitFor();
  });

  it("the_viewer_reads_through_the_session_and_puts_no_token_in_a_url", async () => {
    const reads = backend.requests.filter((r) => r.path.includes("/content"));
    expect(reads.length).toBeGreaterThan(0);
    for (const read of reads) {
      expect(read.path).not.toContain(CSRF_TOKEN);
      expect(read.headers["x-stube-csrf"]).toBeUndefined();
    }
  });

  it("names the services the app does not provide, and does not fake them", () => {
    const refused = posted.map((m) => m.method).filter((m) => UNAVAILABLE.has(m));
    expect(refused).toContain("events.subscribe");
    expect(warnings).toContain("events.subscribe is not available in this app yet");
  });

  it("follows the app's theme", async () => {
    const transition = () =>
      page.evaluate(() => {
        const button = document.getElementById("module")!.shadowRoot!.querySelector("button.button")!;
        return getComputedStyle(button).transitionDuration;
      });
    expect(await transition()).not.toBe("0s");
    await page.evaluate(() =>
      (window as any).__stubeBridgePush("theme", { scheme: "dark", contrast: "more", reducedMotion: true }),
    );
    await expect
      .poll(() => page.evaluate(() => ({ ...document.documentElement.dataset })))
      .toMatchObject({ theme: "dark", contrast: "more", motion: "reduce" });
    expect(await transition()).toBe("0s");
  });

  it("gives the module and the app no token", async () => {
    expect(JSON.stringify(posted)).not.toContain(CSRF_TOKEN);
    const stored = await page.evaluate(() => ({
      cookie: document.cookie,
      local: JSON.stringify({ ...localStorage }),
      session: JSON.stringify({ ...sessionStorage }),
    }));
    expect(stored.cookie).toBe("");
    expect(stored.local + stored.session).not.toContain(CSRF_TOKEN);
  });

  it("opens a pasted folder after ready and returns home on Back", async () => {
    const start = posted.length;
    history.splice(0, history.length, "/");
    await page.reload({ waitUntil: "domcontentloaded" });
    await expect.poll(() => posted.slice(start).some((message) => message.method === "ready")).toBe(true);
    const path = `/folder/${REPORTS}`;
    history.push(path);
    await page.evaluate((to) => (window as any).__stubeBridgePush("route", { path: to }), path);
    await page.getByText("notes.txt").first().waitFor();
    await back();
    await page.getByText("Quarterly report.pdf").first().waitFor();
    expect(history).toEqual(["/"]);
    expect(errors).toEqual([]);
  });

  it("edits a local note offline and uploads the edit after reconnecting", async () => {
    await page.context().setOffline(true);
    try {
      await page.getByRole("button", { name: "Upload", exact: true }).first().click();
      await page.getByRole("menuitem", { name: "Edit offline note" }).click();
      await page.getByLabel("Markdown file").setInputFiles({
        name: "directions.md",
        mimeType: "text/markdown",
        buffer: Buffer.from("# Bridge"),
      });
      const editor = page.getByRole("textbox", { name: /^Text of/ });
      await editor.waitFor();
      expect(await editor.innerText()).toContain("Bridge");
      await editor.fill("# Detour");
      await page.getByLabel("Map or photo").setInputFiles({
        name: "map.png",
        mimeType: "image/png",
        buffer: Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=", "base64"),
      });
      await page.getByAltText("map.png").evaluate((image: HTMLImageElement) => image.decode());
    } finally {
      await page.context().setOffline(false);
    }
    const saved = page.waitForResponse((response) => response.url().endsWith("/api/files/v1/files") && response.status() === 201);
    await page.getByRole("button", { name: "Upload copy" }).click();
    expect((await saved).request().postDataJSON()).toMatchObject({ name: "directions.md", on_conflict: "rename" });
    expect(lastChunk).toBe("# Detour");
    expect(errors).toEqual([]);
  });

  it("never loads Files into a session the app did not open it for", async () => {
    const other = await browser.newPage();
    const importedBundles: string[] = [];
    const answers: Posted[] = [];
    other.on("request", (request) => {
      if (request.url().includes("/ui/modules/files/")) importedBundles.push(request.url());
    });
    await other.exposeFunction("__stubeOut", (raw: string) => {
      const message = JSON.parse(raw) as Posted;
      answers.push(message);
      const reply = { error: { code: "session-mismatch", message: "no" } };
      void other.evaluate(([id, answer]) => (window as any).__stubeBridgeReply(id, answer), [message.id, reply] as const);
    });
    await other.addInitScript(() => {
      (window as any).StubeBridge = { postMessage: (raw: string) => (window as any).__stubeOut(raw) };
    });
    await other.goto(`${backend.origin}/__host`);
    await expect.poll(() => answers.map((m) => m.method)).toContain("failed");
    expect(answers.find((m) => m.method === "failed")!.args).toMatchObject({ code: "session-mismatch" });
    expect(answers.map((m) => m.method)).not.toContain("ready");
    expect(importedBundles).toEqual([]);
    expect(await other.getByText("Quarterly report.pdf").count()).toBe(0);
    await other.close();
  });
});

it.each(["owner", "viewer"])("mac_conflict_visible_to_owner_only (%s)", async (role) => {
  const report = `/api/files/v1/folders/${local(REPORTS)}/sync-report`;
  const states = ["conflict", "checked"];
  const host = await startBackend({
    hostPage: filesHostPage({ route: `/folder/${REPORTS}` }),
    api(request) {
      if (request.path === `/api/files/v1/nodes/${local(REPORTS)}/path`)
        return { body: { items: role === "owner" ? [node(HOME, "Home")] : [] } };
      if (request.path !== report) return api(request);
      const state = role === "owner" ? states.shift() : undefined;
      return state
        ? { body: { state, received_at: new Date().toISOString(), stale: false } }
        : { status: 404, body: { type: "urn:stube:problem:not-found", status: 404 } };
    },
  });
  try {
    const { page: embedded } = await openFilesHost(browser, host, { width: 1200, height: 840 });
    try {
      await embedded.getByText("notes.txt", { exact: true }).first().waitFor();
      const details = embedded.getByRole("button", { name: "Details", exact: true });
      if ((await details.getAttribute("aria-pressed")) !== "true") await details.click();
      const check = embedded.getByRole("button", { name: "Check desktop sync" });
      await embedded.getByRole("button", { name: "Details", exact: true, pressed: true }).waitFor();
      if (role === "owner") {
        for (const message of [/^Desktop reported a conflict\./, /^Desktop reported a completed check\./, /^Desktop report unavailable\./]) {
          await check.click();
          await embedded.getByText(message).first().waitFor();
        }
      } else {
        expect(await check.count()).toBe(0);
      }
      expect(await embedded.getByText(/Desktop reported/).count()).toBe(0);
      const methods = host.requests.filter((r) => r.path === report).map((r) => r.method);
      expect(methods).toEqual(role === "owner" ? ["GET", "GET", "GET"] : []);
    } finally {
      await embedded.close();
    }
  } finally {
    await host.close();
  }
});
