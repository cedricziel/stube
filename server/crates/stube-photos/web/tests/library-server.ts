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
    library: new Map<string, string>(),
    calls: [] as { route: string; body: unknown; key: string | null }[],
    /** Answers in the server's place; `after` lets the server act first. */
    on: (() => null) as (call: { route: string; body: unknown }) => Response | Error | null,
    after: (() => null) as (call: { route: string; body: unknown }) => Response | Error | null,
  };
  let next = 0;
  const id = (kind: string): string => `stube:${kind}:${String((next += 1))}`;
  const seen = (folder: string): boolean =>
    state.shared.has(folder) || nodes.some((node) => node.id === folder && seen(node.parent));

  async function answer(route: string, url: URL, init: RequestInit, body: Record<string, unknown>): Promise<Response> {
    const path = url.pathname;
    if (route === "GET /api/files/v1/spaces") return Response.json({ items: [{ kind: "home", root: state.home }] });
    if (route === "GET /api/v1/me/households") return Response.json({ items: [{ id: HOUSEHOLD, current: true }] });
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
      const taken = nodes.find((n) => n.parent === parent && n.name.toLowerCase() === name.toLowerCase());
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
      if (blake3 && !name.endsWith(".xmp")) state.library.set(blake3, `asset-${blake3}`);
      return Response.json(node, { status: 201 });
    }
    const uuid = path.split("/")[5];
    const folder = nodes.find((n) => n.id.endsWith(`:${uuid ?? ""}`));
    if (path.startsWith("/api/files/v1/nodes/"))
      return folder && !seen(folder.id)
        ? Response.json(folder, { headers: { "stube-private-home": "true" } })
        : problem(403);
    if (path.endsWith("/children"))
      return Response.json({
        items: nodes.filter((n) => n.parent === folder?.id),
      });
    if (path === "/api/photos/v1/assets/lookup") {
      const asked = body["blake3"] as string[];
      return Response.json({
        found: Object.fromEntries(asked.flatMap((h) => (state.library.has(h) ? [[h, state.library.get(h)]] : []))),
      });
    }
    if (path === "/api/v1/shares") return Response.json({ items: [] });
    if (path === "/api/v1/share-links")
      return Response.json({
        items: state.linked.has(url.searchParams.get("object") ?? "") ? [{}] : [],
      });
    if (route === "GET /api/photos/v1/albums") return Response.json({ items: albums, next_cursor: null });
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
    const album = albums.find((a) => path.includes(encodeURIComponent(a.id)) || a.id.endsWith(`:${uuid ?? ""}`));
    if (album && path.endsWith("/assets")) {
      const sent = body["assets"] as string[];
      const added = sent.filter((asset) => !album.items.has(asset));
      for (const asset of added) album.items.add(asset);
      return Response.json({
        added,
        skipped: sent.filter((a) => !added.includes(a)).map((a) => ({ id: a, reason: "already-present" })),
      });
    }
    throw new Error(`no route ${route}`);
  }

  const fetch = async (path: string, init: RequestInit = {}): Promise<Response> => {
    init.signal?.throwIfAborted();
    const url = new URL(path, "http://test");
    const route = `${init.method ?? "GET"} ${url.pathname}`;
    const key = new Headers(init.headers).get("idempotency-key");
    const body = (typeof init.body === "string" ? JSON.parse(init.body) : {}) as Record<string, unknown>;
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
  return {
    ...state,
    state,
    api: { fetch } as ApiAccess,
    nodes,
    albums,
    /** The files by path, with their text. */
    files: (): Record<string, string | undefined> =>
      Object.fromEntries(nodes.filter((n) => n.blake3).map((n) => [pathOf(n), blobs.get(n.blake3 ?? "")])),
    created: (): string[] => nodes.filter((n) => n.blake3 && !n.name.endsWith(".xmp")).map((n) => n.name),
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
