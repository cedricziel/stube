/** An in-memory stand-in for the notebook and content routes, for the tests of Notes. */
import type { ApiAccess, ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { within } from "@testing-library/dom";
import { mount as mountWindow } from "../src/index.ts";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import type { Entry, Notebook } from "../src/notes/api.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import { fakeServer } from "./upload-server.ts";

export const BOOK = folderId(1);
export const HOME = folderId(100);

interface Stored {
  name: string;
  parent: string;
  text: string;
  version: number;
}

export function notesServer() {
  const uploading = fakeServer();
  const blobs = new Map<string, string>();
  const books: Notebook[] = [];
  const folders = new Map<string, { name: string; parent: string }>();
  const files = new Map<string, Stored>();
  const server = {
    books,
    folders,
    files,
    /** `"<METHOD> <path>"` of every request but uploads. */
    log: [] as string[],
    /** The notes that link to a note. */
    linked: new Map<string, string[]>(),
    /** Those of them that stay as they are when a note is renamed. */
    kept: new Set<string>(),
    /** Whether the person may open the whole notebook. */
    whole: true,
    /** The most notes whose links one rename changes. */
    most: 200,
    /** The notes that hold a tag. */
    tags: new Map<string, string[]>(),
    /** What the last move back listed. */
    undone: [] as { id: string; version: number }[],
    /** The earlier texts of a note, the newest first. */
    earlier: new Map<string, { text: string; version: number }[]>(),
    /** Whether the person may see them. */
    history: true,
    /** Files that are there and that the person may not see. */
    hidden: new Set<string>(),
    /** What was deleted, as it was. */
    trash: new Map<string, Stored>(),
    /** The keys of the requests that delete and bring back. */
    keys: [] as (string | null)[],
    /** Keyed writes, including replays. */
    writes: [] as {
      method: string;
      path: string;
      key: string | null;
      ifMatch: string | null;
      body: string;
      text: string;
      replay: boolean;
      reused: boolean;
    }[],
    /** Answers instead of the route. */
    fail: undefined as
      | ((
          method: string,
          path: string,
          init: RequestInit,
        ) => Response | undefined)
      | undefined,
    /** What the text search answers for its words: a note and the excerpt, and whether it saw all. */
    texts: new Map<
      string,
      { items: { id: string; snippet: string }[]; truncated?: boolean }
    >(),
    /** Pages of the flat list hold this many. */
    page: 2000,
    /** Whether content answers carry their version as an entity tag. */
    etags: true,
    api: undefined as unknown as ApiAccess,
  };
  /** Completed keyed writes: a matching retry gets the same answer, another request is refused. */
  const answered = new Map<
    string,
    {
      fingerprint: string;
      status: number;
      headers: [string, string][];
      body: string;
    }
  >();
  const gone = () => problem(404, "urn:stube:problem:not-found", "Not found");
  const entries = (): Entry[] => [
    ...[...folders].map(([id, folder]) => ({
      id,
      ...folder,
      kind: "folder" as const,
      modified_at: "2026-12-01T10:00:00Z",
    })),
    ...[...files]
      .filter(([id]) => !server.hidden.has(id))
      .map(([id, { name, parent, version }]) => ({
        id,
        name,
        parent,
        kind: "file" as const,
        modified_at: `2026-12-02T10:00:${String(version).padStart(2, "0")}Z`,
      })),
  ];
  const within_ = (book: string): Entry[] => {
    const all = entries();
    const known = new Set([book]);
    for (let size = 0; size !== known.size;) {
      size = known.size;
      for (const one of all) if (known.has(one.parent)) known.add(one.id);
    }
    return all.filter((one) => known.has(one.id) && one.id !== book);
  };

  const keep = (id: string, { text, version }: Stored): void => {
    server.earlier.set(id, [
      { text, version },
      ...(server.earlier.get(id) ?? []),
    ]);
  };

  function route(method: string, path: string, init: RequestInit): Response {
    const headers = new Headers(init.headers);
    const url = new URL(path, "http://stube.test");
    if (url.pathname === "/api/files/v1/notebooks") {
      if (method === "GET") return Response.json({ items: books });
      const body = JSON.parse(init.body as string) as {
        name?: string;
        folder?: string;
        ensure?: boolean;
      };
      const own = body.ensure ? books.find((one) => one.own) : undefined;
      if (own) return Response.json(own);
      const id =
        body.folder ?? (books.length ? folderId(600 + books.length) : BOOK);
      const name = body.name ?? folders.get(id)?.name ?? "";
      books.push({ id, name, own: true, shared: false, can_edit: true });
      return Response.json(books.at(-1), { status: 201 });
    }
    const removed = /^\/api\/files\/v1\/notebooks\/([\w-]+)$/.exec(
      url.pathname,
    );
    if (removed && method === "DELETE") {
      const at = books.findIndex((one) => pathId(one.id) === removed[1]);
      if (at < 0) return gone();
      books.splice(at, 1);
      return new Response(null, { status: 204 });
    }
    if (url.pathname === "/api/files/v1/search") {
      const { items, truncated } = server.texts.get(
        url.searchParams.get("q") ?? "",
      ) ?? { items: [] };
      return Response.json({
        items,
        next_cursor: null,
        truncated: truncated ?? false,
      });
    }
    if (url.pathname === "/api/v1/authz/check")
      return Response.json({ allowed: true });
    if (method === "GET" && url.pathname === "/api/files/v1/spaces")
      return Response.json({
        items: [
          { id: "stube:files:space:1", kind: "home", name: null, root: HOME },
        ],
      });
    if (method === "POST" && url.pathname === "/api/files/v1/folders") {
      const { name, parent } = JSON.parse(init.body as string) as {
        name: string;
        parent: string;
      };
      const id = folderId(500 + folders.size);
      folders.set(id, { name, parent });
      return Response.json(
        { id, kind: "folder", name, parent },
        { status: 201 },
      );
    }
    const node =
      /^\/api\/files\/v1\/(?:nodes|folders)\/([\w-]+)(\/children)?$/.exec(
        url.pathname,
      );
    if (node && method === "GET") {
      const id = folderId(0).replace(/[\w-]+$/, node[1] ?? "");
      // The server names the root itself, and clients say what the space is called.
      if (id === HOME && !node[2])
        return Response.json({
          id,
          kind: "folder",
          name: "Home",
          parent: null,
        });
      const all = [...folders].map(([one, folder]) => ({
        id: one,
        kind: "folder",
        ...folder,
      }));
      if (node[2]) {
        const items: { id: string; name: string; kind: string }[] = all.filter(
          (one) => one.parent === id,
        );
        const wanted = url.searchParams.get("name");
        if (wanted !== null) {
          for (const [one, { name, parent }] of files)
            if (parent === id && !server.hidden.has(one))
              items.push({ id: one, kind: "file", name });
          const key = (name: string): string =>
            name.normalize("NFC").toLowerCase();
          return Response.json({
            items: items.filter(({ name }) => key(name) === key(wanted)),
            next_cursor: null,
            state: "1",
          });
        }
        return Response.json({ items, next_cursor: null, state: "1" });
      }
      const file = `stube:files:file:${node[1] ?? ""}`;
      const found = files.get(file);
      if (found)
        return Response.json({
          id: file,
          kind: "file",
          name: found.name,
          parent: found.parent,
          size: found.text.length,
          media_type: "text/markdown",
          available: true,
          origin: "managed",
          version: found.version,
        });
      return Response.json(
        all.find((one) => one.id === id) ?? { id, kind: "folder", name: "" },
      );
    }
    const id = `stube:files:file:${url.pathname.split("/")[5] ?? ""}`;
    if (node && method === "DELETE") {
      const file = files.get(id);
      if (!file) return gone();
      server.trash.set(id, file);
      server.keys.push(headers.get("idempotency-key"));
      files.delete(id);
      return new Response(null, { status: 204 });
    }
    if (method === "POST" && /\/trash\/[\w-]+\/restore$/.test(url.pathname)) {
      const file = server.trash.get(id);
      if (!file) return gone();
      server.trash.delete(id);
      server.keys.push(headers.get("idempotency-key"));
      // Its folder may be gone and its name taken, as on the server.
      if (file.parent !== BOOK && !folders.has(file.parent)) file.parent = HOME;
      const taken = [...files.values()].some(
        (one) => one.name === file.name && one.parent === file.parent,
      );
      if (taken) file.name = file.name.replace(/(\.\w+)$/, " (1)$1");
      files.set(id, file);
      return Response.json({
        id,
        kind: "file",
        name: file.name,
        parent: file.parent,
      });
    }
    const tagged = /^\/api\/files\/v1\/notebooks\/([\w-]+)\/tags$/.exec(
      url.pathname,
    );
    if (tagged) {
      const items = [...server.tags].map(([tag, notes]) => ({
        tag,
        notes: notes.length,
      }));
      return Response.json({ items, truncated: false });
    }
    const list = /^\/api\/files\/v1\/notebooks\/([\w-]+)\/notes$/.exec(
      url.pathname,
    );
    if (list) {
      const book = books.find((one) => pathId(one.id) === list[1]);
      if (!book) return gone();
      const tag = url.searchParams.get("tag");
      const pictures = url.searchParams.get("show") === "pictures";
      const all = within_(book.id).filter(
        (one) =>
          (tag === null || server.tags.get(tag)?.includes(one.id)) &&
          (one.kind === "folder" || /\.md$/i.test(one.name) !== pictures),
      );
      const etag = `"${String(JSON.stringify(all).length)}-${all.map((e) => e.modified_at.slice(17, 19)).join("")}"`;
      if (headers.get("if-none-match") === etag)
        return new Response(null, { status: 304 });
      const from = Number(url.searchParams.get("cursor") ?? 0);
      const items = all.slice(from, from + server.page);
      const next =
        from + server.page < all.length ? String(from + server.page) : null;
      return Response.json({ items, next_cursor: next }, { headers: { etag } });
    }
    const linked = /^\/api\/files\/v1\/files\/([\w-]+)\/note-links$/.exec(
      url.pathname,
    );
    if (linked) {
      const names =
        server.linked.get(`stube:files:file:${linked[1] ?? ""}`) ?? [];
      return Response.json({
        linked_from: names.map((id) => ({ id, name: files.get(id)?.name })),
        truncated: false,
      });
    }
    const renamed = /^\/api\/files\/v1\/files\/([\w-]+)\/note-rename$/.exec(
      url.pathname,
    );
    if (renamed) {
      const id = `stube:files:file:${renamed[1] ?? ""}`;
      const file = files.get(id);
      if (!file) return gone();
      const body = JSON.parse(init.body as string) as {
        name: string;
        dry_run?: boolean;
        change_links?: boolean;
      };
      const name = `${body.name}.md`;
      const from =
        server.whole && body.change_links !== false
          ? (server.linked.get(id) ?? [])
          : [];
      const many = from.length > server.most;
      const taken = [...files].some(
        ([one, { name: other, parent }]) =>
          one !== id && other === name && parent === file.parent,
      );
      if (!body.dry_run) {
        if (taken)
          return problem(
            409,
            "urn:stube:problem:conflict",
            "The name is taken",
          );
        if (many)
          return problem(
            409,
            "urn:stube:problem:files:too-many-links",
            "Too many notes link to this note",
          );
        const [before, after] = [file.name.slice(0, -3), body.name];
        file.name = name;
        file.version += 1;
        for (const one of from.filter((one) => !server.kept.has(one))) {
          const other = files.get(one);
          if (!other) continue;
          other.text = other.text.replaceAll(`[[${before}]]`, `[[${after}]]`);
          if (one !== id) other.version += 1;
        }
      }
      if (many)
        return Response.json({
          id,
          name,
          changed: 0,
          not_changed: from.length,
          links_checked: true,
          too_many_links: true,
        });
      const kept = from.filter((one) => server.kept.has(one)).length;
      return Response.json({
        id,
        name,
        changed: from.length - kept,
        not_changed: kept,
        links_checked: server.whole && body.change_links !== false,
        too_many_links: false,
      });
    }
    if (url.pathname.endsWith("/members"))
      return Response.json({ items: [], next_cursor: null });
    if (/\/files\/[\w-]+\/versions/.test(url.pathname)) {
      const file = files.get(id);
      if (!file || !server.history) return gone();
      const back = /\/versions\/(\d+)\/restore$/.exec(url.pathname);
      if (back) {
        if (headers.get("if-match") !== `"${String(file.version)}"`)
          return problem(
            412,
            "urn:stube:problem:precondition-failed",
            "Precondition failed",
          );
        const found = server.earlier
          .get(id)
          ?.find((one) => one.version === Number(back[1]));
        if (!found) return gone();
        keep(id, file);
        file.text = found.text;
        file.version += 1;
      }
      const said = /\/versions\/(\d+)\/text$/.exec(url.pathname);
      if (said) {
        const found = server.earlier
          .get(id)
          ?.find((one) => one.version === Number(said[1]));
        return found
          ? Response.json({ version: found.version, text: found.text })
          : gone();
      }
      // Each save is a day of its own.
      const day = (version: number): string =>
        `2026-12-${String(version).padStart(2, "0")}T10:00:00Z`;
      return Response.json({
        content_etag: `"${String(file.version)}"`,
        keeps_all: true,
        previous: null,
        current: { size: file.text.length, saved_at: day(file.version) },
        items: (server.earlier.get(id) ?? []).map(({ text, version }) => ({
          version,
          size: text.length,
          saved_at: day(version),
          replaced_at: day(version + 1),
        })),
        next_cursor: null,
      });
    }
    if (method === "POST" && url.pathname.endsWith("/note-move")) {
      const file = files.get(id);
      if (!file) return gone();
      const body = JSON.parse(init.body as string) as {
        parent: string;
        dry_run?: boolean;
        change_links?: boolean;
        undo?: { id: string; version: number }[];
      };
      const checked = server.whole && body.change_links !== false;
      const from = checked ? (server.linked.get(id) ?? []) : [];
      const many = from.length > server.most;
      if (many && !body.dry_run)
        return problem(
          409,
          "urn:stube:problem:files:too-many-links",
          "Too many notes link to this note",
        );
      const stay = many ? from : from.filter((one) => server.kept.has(one));
      const changed = from.filter((one) => !stay.includes(one));
      if (!body.dry_run) {
        file.parent = body.parent;
        server.undone = body.undo ?? [];
        for (const one of changed) {
          const other = files.get(one);
          if (other) other.version += 1;
        }
      }
      return Response.json({
        id,
        parent: body.parent,
        changed: changed.length,
        not_changed: stay.length,
        kept: stay.map((one) => ({ id: one, name: files.get(one)?.name })),
        changes: body.dry_run
          ? []
          : changed.map((one) => ({
              id: one,
              version: files.get(one)?.version,
            })),
        links_checked: checked,
        too_many_links: many,
      });
    }
    const content = /^\/api\/files\/v1\/files\/([\w-]+)\/content$/.exec(
      url.pathname,
    );
    if (content) {
      const id = `stube:files:file:${content[1] ?? ""}`;
      const file = files.get(id);
      if (!file) return gone();
      const etag = (): string => `"${String(file.version)}"`;
      const tags = (): { etag?: string } =>
        server.etags ? { etag: etag() } : {};
      if (method === "GET") return new Response(file.text, { headers: tags() });
      if (headers.get("if-match") !== etag())
        return problem(
          412,
          "urn:stube:problem:precondition-failed",
          "Precondition failed",
        );
      const { blob } = JSON.parse(init.body as string) as { blob: string };
      const next = blobs.get(blob) ?? "";
      if (next !== file.text) {
        keep(id, file);
        file.text = next;
        file.version += 1;
      }
      return Response.json(
        {
          id,
          kind: "file",
          name: file.name,
          parent: file.parent,
          modified_at: `2026-12-02T10:00:${String(file.version).padStart(2, "0")}Z`,
        },
        { headers: tags() },
      );
    }
    if (method === "POST" && url.pathname === "/api/files/v1/files") {
      const body = JSON.parse(init.body as string) as {
        name: string;
        parent: string;
        blob: string;
      };
      const taken = [...files.values()].some(
        (file) => file.name === body.name && file.parent === body.parent,
      );
      const name = taken ? body.name.replace(/(\.\w+)$/, " (1)$1") : body.name;
      const id = fileId(500 + files.size);
      files.set(id, {
        name,
        parent: body.parent,
        text: blobs.get(body.blob) ?? "",
        version: 1,
      });
      return Response.json(
        {
          id,
          kind: "file",
          name,
          parent: body.parent,
          modified_at: "2026-12-02T10:00:01Z",
        },
        { status: 201 },
      );
    }
    return gone();
  }

  server.api = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: async (path, init = {}) => {
      const method = (init.method ?? "GET").toUpperCase();
      if (path.startsWith("/api/v1/uploads")) {
        const response = await uploading.api.fetch(path, init);
        if (method === "PATCH" && response.status === 201) {
          const { blake3 } = (await response.clone().json()) as {
            blake3: string;
          };
          blobs.set(blake3, await (init.body as Blob).text());
        }
        return response;
      }
      server.log.push(`${method} ${path}`);
      const failed = server.fail?.(method, path, init);
      if (failed) return failed;
      return keyed(method, path, init);
    },
  };

  async function keyed(
    method: string,
    path: string,
    init: RequestInit,
  ): Promise<Response> {
    const url = new URL(path, "http://stube.test");
    const isContent =
      method === "PUT" &&
      /^\/api\/files\/v1\/files\/[\w-]+\/content$/.test(url.pathname);
    const isCreate =
      method === "POST" && url.pathname === "/api/files/v1/files";
    if (!isContent && !isCreate) return route(method, path, init);
    const headers = new Headers(init.headers);
    const key = headers.get("idempotency-key");
    const body = typeof init.body === "string" ? init.body : "";
    let text = "";
    try {
      const { blob } = JSON.parse(body) as { blob?: string };
      if (blob) text = blobs.get(blob) ?? "";
    } catch {
      // The route reports a malformed body.
    }
    const entry = {
      method,
      path: url.pathname,
      key,
      ifMatch: headers.get("if-match"),
      body,
      text,
      replay: false,
      reused: false,
    };
    server.writes.push(entry);
    if (!key) return route(method, path, init);
    const fingerprint = JSON.stringify([
      method,
      url.pathname,
      url.search,
      (headers.get("content-type") ?? "").toLowerCase(),
      headers.get("if-match") ?? "",
      body,
    ]);
    const stored = answered.get(key);
    if (stored) {
      if (stored.fingerprint !== fingerprint) {
        entry.reused = true;
        return problem(
          422,
          "urn:stube:problem:idempotency-key-reused",
          "Idempotency key reused",
        );
      }
      entry.replay = true;
      const replayed = new Headers(stored.headers);
      replayed.set("idempotency-replayed", "true");
      return new Response(stored.body, {
        status: stored.status,
        headers: replayed,
      });
    }
    const response = route(method, path, init);
    if (response.status < 500) {
      answered.set(key, {
        fingerprint,
        status: response.status,
        headers: [...response.headers.entries()],
        body: await response.clone().text(),
      });
    }
    return response;
  }
  return server;
}

export type NotesServer = ReturnType<typeof notesServer>;

/** A notebook with a folder and three notes. */
export function filled(): NotesServer {
  const server = notesServer();
  server.books.push({
    id: BOOK,
    name: "Notes",
    own: true,
    shared: false,
    can_edit: true,
  });
  const trips = folderId(2);
  server.folders.set(trips, { name: "Trips", parent: BOOK });
  const add = (n: number, name: string, parent: string, text: string): void => {
    server.files.set(fileId(n), { name, parent, text, version: 1 });
  };
  add(10, "Packing list.md", trips, "Shoes and a map");
  add(11, "Garden.md", BOOK, "Beans in May");
  add(12, "Backpack repair.md", BOOK, "New strap");
  return server;
}

/** A window that is not open yet, and follows its own navigation. */
function notesWindow(
  server: NotesServer,
  path: string,
  module: "notes" | "files",
  locale = "en",
) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = createTestContext({
    module: { id: module, version: "0.1.0" },
    route: path,
  });
  const listeners = new Set<(route: ModuleContext["route"]) => void>();
  const guards = new Set<() => boolean | Promise<boolean>>();
  const navigate: ModuleContext["navigate"] = (to, opts) => {
    base.navigate(to, opts);
    const url = new URL(to, "http://stube.test");
    for (const tell of listeners)
      tell({ path: url.pathname, query: url.searchParams });
  };
  const ctx: ModuleContext = {
    ...base,
    session: { ...base.session, locale },
    api: server.api,
    navigate,
    onRouteChange: (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    window: Object.assign(
      Object.create(base.window) as ModuleContext["window"],
      {
        onBeforeClose: (cb: () => boolean | Promise<boolean>) => {
          guards.add(cb);
          return () => guards.delete(cb);
        },
      },
    ),
  };
  return {
    el,
    ctx,
    calls: base.calls,
    ui: within(el),
    navigate,
    /** Asks as the shell does before it closes the window. */
    close: async (): Promise<boolean> =>
      (await Promise.all([...guards].map(async (guard) => guard()))).every(
        Boolean,
      ),
  };
}

/** Mounts Notes in English. */
export function openNotes(
  server: NotesServer,
  path = "/",
  module: "notes" | "files" = "notes",
) {
  const opened = notesWindow(server, path, module);
  const handle = mount(opened.el, opened.ctx);
  return { ...opened, unmount: () => handle.unmount() };
}

/** Mounts a window in the language `locale`. */
export async function openNotesIn(
  locale: string,
  server: NotesServer,
  path = "/",
  module: "notes" | "files" = "notes",
) {
  const opened = notesWindow(server, path, module, locale);
  const handle = await mountWindow(opened.el, opened.ctx);
  return { ...opened, unmount: () => handle.unmount() };
}

export const notePath = (note: string, book = BOOK): string =>
  `/book/${book}/note/${note}`;
