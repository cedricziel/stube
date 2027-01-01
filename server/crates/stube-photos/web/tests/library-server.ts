import type { ApiAccess } from "@stube/sdk";
import { blake3Hex } from "@stube/upload";
import { HOUSEHOLD, problem } from "./upload-fake.ts";

export const HOME = "stube:files:folder:home";

interface Node {
  readonly id: string;
  readonly parent: string;
  readonly name: string;
  readonly blake3: string | null;
  readonly body: Record<string, unknown>;
}

/** A small Stube behind the import: a private home, uploads, the lookup and albums. */
export function libraryServer() {
  const nodes: Node[] = [];
  const blobs = new Map<string, string>();
  const waiting = new Map<string, { blob: Blob }>();
  const answers = new Map<string, Response>();
  const albums: {
    id: string;
    title: string;
    shared: boolean;
    items: Set<string>;
  }[] = [];
  const state = {
    home: HOME,
    /** The ids of folders other people can see. */
    shared: new Set<string>(),
    linked: new Set<string>(),
    /** What Photos has in the person's own space, by content hash. */
    library: new Map<string, string>(),
    /** What only others share with them. */
    others: new Map<string, string>(),
    /** The videos of Live Photos, and the hash of their photo. */
    clips: new Map<string, string>(),
    /** The capture time Photos shows, by content hash. */
    taken: new Map<string, string>(),
    /** Where that time comes from; a picture has its own unless said otherwise. */
    dated: new Map<string, string>(),
    /** Content that others see through a share of the file, an album or a link. */
    seen: new Set<string>(),
    /** Makes Live Photos of new files, as Photos does. */
    pairs: false,
    calls: [] as { route: string; body: unknown; key: string | null }[],
    /** Answers in the server's place; `after` lets the server act first. */
    on: (() => null) as (call: {
      route: string;
      body: unknown;
    }) => Response | Error | null,
    after: (() => null) as (call: {
      route: string;
      body: unknown;
    }) => Response | Error | null,
  };
  let next = 0;
  const id = (kind: string): string => `stube:${kind}:${String((next += 1))}`;
  const seen = (folder: string): boolean =>
    state.shared.has(folder) ||
    nodes.some((node) => node.id === folder && seen(node.parent));

  const stem = (name: string): string => name.slice(0, name.lastIndexOf("."));
  function pair(folder: string): void {
    const held = nodes.filter(
      (n) => n.parent === folder && n.blake3 && !n.name.endsWith(".xmp"),
    );
    for (const clip of held.filter((n) => /\.(?:mp4|mov)$/i.test(n.name))) {
      const still = held.find(
        (n) => n !== clip && stem(n.name) === stem(clip.name),
      );
      if (still?.blake3 && clip.blake3)
        state.clips.set(clip.blake3, still.blake3);
    }
  }

  async function answer(
    route: string,
    url: URL,
    init: RequestInit,
    body: Record<string, unknown>,
  ): Promise<Response> {
    const path = url.pathname;
    if (route === "GET /api/files/v1/spaces")
      return Response.json({ items: [{ kind: "home", root: state.home }] });
    if (route === "GET /api/v1/me/households")
      return Response.json({ items: [{ id: HOUSEHOLD, current: true }] });
    if (route === "POST /api/v1/uploads") {
      const at = `/api/v1/uploads/${String((next += 1))}`;
      waiting.set(at, { blob: new Blob([]) });
      return new Response(null, { status: 201, headers: { location: at } });
    }
    const upload = waiting.get(path);
    if (upload && init.method === "PATCH") {
      upload.blob = new Blob([upload.blob, init.body as Blob]);
      const blake3 = await blake3Hex(upload.blob);
      blobs.set(blake3, await upload.blob.text());
      return Response.json({ blake3 }, { status: 201 });
    }
    if (upload)
      return new Response(null, {
        headers: { "upload-offset": String(upload.blob.size) },
      });
    if (path === "/api/files/v1/files" || path === "/api/files/v1/folders") {
      const parent = String(body["parent"]);
      if (body["private_home_only"] !== true || seen(parent))
        return problem(403, { type: "urn:stube:problem:forbidden" });
      const name = String(body["name"]);
      const taken = nodes.find(
        (n) =>
          n.parent === parent && n.name.toLowerCase() === name.toLowerCase(),
      );
      if (taken)
        return problem(409, {
          type: "urn:stube:problem:files:name-conflict",
          existing: taken.id,
        });
      const blake3 = typeof body["blob"] === "string" ? body["blob"] : null;
      const node = {
        id: id(blake3 ? "files:file" : "files:folder"),
        parent,
        name,
        blake3,
        body,
      };
      nodes.push(node);
      if (blake3 && !name.endsWith(".xmp"))
        state.library.set(blake3, `asset-${blake3}`);
      if (state.pairs) pair(parent);
      return Response.json(node, { status: 201 });
    }
    if (path === "/api/files/v1/nodes/stat")
      return Response.json({
        items: nodes.filter((n) => (body["ids"] as string[]).includes(n.id)),
        not_found: [],
      });
    const uuid = path.split("/")[5];
    if (route.startsWith("GET /api/photos/v1/assets/")) {
      const hash = [...state.library].find(([, asset]) => asset === uuid)?.[0];
      const file = nodes.find((n) => n.blake3 === hash);
      return file && hash
        ? Response.json({
            kind: /\.mp4$/i.test(file.name) ? "video" : "photo",
            taken_at: state.taken.get(hash) ?? "2009-07-01T12:06:40Z",
            sources: { taken: state.dated.get(hash) ?? "exif" },
            seen_by_others: state.seen.has(hash),
            source: { file: file.id },
          })
        : problem(404);
    }
    const folder = nodes.find((n) => n.id.endsWith(`:${uuid ?? ""}`));
    if (path.startsWith("/api/files/v1/nodes/"))
      return folder && !seen(folder.id)
        ? Response.json(folder, { headers: { "stube-private-home": "true" } })
        : problem(403);
    if (path.endsWith("/children")) {
      const at = Number(url.searchParams.get("cursor") ?? 0);
      const end =
        at + Math.min(200, Number(url.searchParams.get("limit") ?? 50));
      const held = nodes.filter((n) => n.parent === folder?.id);
      return Response.json({
        items: held.slice(at, end),
        next_cursor: end < held.length ? String(end) : null,
      });
    }
    if (path === "/api/photos/v1/assets/lookup") {
      const asked = body["blake3"] as string[];
      const map = (
        of: (hash: string) => string | undefined,
      ): Record<string, string> =>
        Object.fromEntries(
          asked.flatMap((h) => (of(h) ? [[h, of(h) ?? ""]] : [])),
        );
      return Response.json({
        found: map(
          (h) =>
            state.others.get(h) ??
            (state.clips.has(h) ? undefined : state.library.get(h)),
        ),
        own: map((h) => state.library.get(state.clips.get(h) ?? h)),
      });
    }
    if (path === "/api/v1/shares") return Response.json({ items: [] });
    if (path === "/api/v1/share-links")
      return Response.json({
        items: state.linked.has(url.searchParams.get("object") ?? "")
          ? [{}]
          : [],
      });
    if (route === "GET /api/photos/v1/albums")
      return Response.json({ items: albums, next_cursor: null });
    if (route === "POST /api/photos/v1/albums") {
      const album = {
        id: id("photos:album"),
        title: String(body["title"]),
        shared: false,
        items: new Set<string>(),
      };
      albums.push(album);
      return Response.json(album, { status: 201 });
    }
    const album = albums.find(
      (a) =>
        path.includes(encodeURIComponent(a.id)) ||
        a.id.endsWith(`:${uuid ?? ""}`),
    );
    if (album && path.endsWith("/assets")) {
      const sent = body["assets"] as string[];
      const clips = new Set(
        [...state.clips.keys()].map((hash) => state.library.get(hash)),
      );
      const added = sent.filter(
        (asset) => !album.items.has(asset) && !clips.has(asset),
      );
      for (const asset of added) album.items.add(asset);
      return Response.json({
        added,
        skipped: sent
          .filter((a) => !added.includes(a))
          .map((a) => ({
            id: a,
            reason: clips.has(a) ? "not-found" : "already-present",
          })),
      });
    }
    throw new Error(`no route ${route}`);
  }

  const fetch = async (
    path: string,
    init: RequestInit = {},
  ): Promise<Response> => {
    init.signal?.throwIfAborted();
    const url = new URL(path, "http://test");
    const route = `${init.method ?? "GET"} ${url.pathname}`;
    const key = new Headers(init.headers).get("idempotency-key");
    const body = (
      typeof init.body === "string" ? JSON.parse(init.body) : {}
    ) as Record<string, unknown>;
    const call = { route, body, key };
    state.calls.push(call);
    const early = state.on(call);
    if (early instanceof Error) throw early;
    if (early) return early;
    const kept = key && answers.get(route + key);
    const response = kept ? kept.clone() : await answer(route, url, init, body);
    if (key) answers.set(route + key, response.clone());
    const late = state.after(call);
    if (late instanceof Error) throw late;
    return late ?? response;
  };
  const pathOf = (node: Node): string => {
    const parent = nodes.find((n) => n.id === node.parent);
    return parent ? `${pathOf(parent)}/${node.name}` : node.name;
  };
  /** Puts a file there that did not come from an import, and its photo into Photos. */
  async function put(path: string, text: string): Promise<void> {
    const parts = path.split("/");
    const name = parts.pop() ?? "";
    let parent = state.home;
    for (const part of parts) {
      let folder = nodes.find((n) => n.parent === parent && n.name === part);
      if (!folder)
        nodes.push(
          (folder = {
            id: id("files:folder"),
            parent,
            name: part,
            blake3: null,
            body: {},
          }),
        );
      parent = folder.id;
    }
    const blake3 = await blake3Hex(new Blob([text]));
    blobs.set(blake3, text);
    nodes.push({ id: id("files:file"), parent, name, blake3, body: {} });
    if (!name.endsWith(".xmp")) state.library.set(blake3, `asset-${blake3}`);
  }
  return {
    ...state,
    state,
    put,
    api: { fetch } as ApiAccess,
    nodes,
    albums,
    /** The files by path, with their text. */
    files: (): Record<string, string | undefined> =>
      Object.fromEntries(
        nodes
          .filter((n) => n.blake3)
          .map((n) => [pathOf(n), blobs.get(n.blake3 ?? "")]),
      ),
    created: (): string[] =>
      nodes
        .filter((n) => n.blake3 && !n.name.endsWith(".xmp"))
        .map((n) => n.name),
  };
}

export const json = (more: object = {}): string =>
  JSON.stringify({
    title: "x",
    description: "At the lake",
    photoTakenTime: { timestamp: "1246450000" },
    geoData: { latitude: 46.5, longitude: 14.25, altitude: 0 },
    ...more,
  });

/** A file as the folder picker gives it. */
export function picked(path: string, text = path): File {
  const file = new File([text], path.slice(path.lastIndexOf("/") + 1), {
    lastModified: 0,
  });
  Object.defineProperty(file, "webkitRelativePath", { value: path });
  return file;
}

// jsdom's Blob has no stream(), which every browser has.
if (!("stream" in Blob.prototype))
  Object.defineProperty(Blob.prototype, "stream", {
    value(this: Blob) {
      return new ReadableStream({
        start: async (controller) => {
          controller.enqueue(new Uint8Array(await this.arrayBuffer()));
          controller.close();
        },
      });
    },
  });
