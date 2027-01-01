/**
 * An in-memory stand-in for blob storage's resumable uploads (spec `resumable-uploads`) and
 * Files' create routes, for upload tests. Hooks let a test break a request or a quota.
 */
import type { ApiAccess } from "@stube/sdk";
import { problem } from "./fixtures.ts";

interface StoredUpload {
  length: number;
  bytes: Uint8Array[];
  offset: number;
  complete: boolean;
  blake3: string | null;
}

export interface CreatedFile {
  parent: string;
  name: string;
  blob: string;
  media_type?: string;
  on_conflict: string;
  modified_at?: string;
  skip_same?: boolean;
}

export interface FakeServer {
  readonly api: ApiAccess;
  readonly uploads: Map<string, StoredUpload>;
  readonly files: CreatedFile[];
  readonly folders: { parent: string; name: string; id: string }[];
  /** Every request as `"<METHOD> <path>"`, with the upload offset for appends. */
  readonly log: string[];
  /** Called before an append is applied; throwing or returning a response cuts it short. */
  onAppend: ((id: string, offset: number) => Response | undefined) | null;
  /** Called on creation; a response replaces the 201. */
  onCreate: ((length: number) => Response | undefined) | null;
  /** Called on every request after logging; throwing or returning a response answers it. */
  onRequest: ((method: string, path: string) => Response | undefined) | null;
  /** The number of appends currently being served. */
  inFlight: number;
  maxInFlight: number;
}

/** A stand-in for the BLAKE3 hex the server computes: a checksum (FNV-1a) and the length. */
export function hashOf(parts: readonly Uint8Array[]): string {
  let sum = 0x811c9dc5;
  let length = 0;
  for (const part of parts) {
    length += part.length;
    for (const byte of part) sum = Math.imul(sum ^ byte, 0x01000193) >>> 0;
  }
  const hex = (value: number) => value.toString(16).padStart(32, "0");
  return hex(sum) + hex(length);
}

export function fakeServer(): FakeServer {
  let next = 0;
  let folderNo = 900;
  const server: FakeServer = {
    uploads: new Map(),
    files: [],
    folders: [],
    log: [],
    onAppend: null,
    onCreate: null,
    onRequest: null,
    inFlight: 0,
    maxInFlight: 0,
    api: {
      mediaUrl: (path) => `https://stube.test${path}`,
      fetch: async (path, init = {}) => {
        const method = (init.method ?? "GET").toUpperCase();
        const headers = new Headers(init.headers);
        // The list asks whether it may say who sees its items; that changes nothing.
        if (path === "/api/v1/authz/check")
          return Response.json({ allowed: false });
        server.log.push(
          method === "PATCH"
            ? `PATCH ${path} @${headers.get("upload-offset") ?? "?"}`
            : `${method} ${path}`,
        );
        const answered = server.onRequest?.(method, path);
        if (answered) return answered;
        if (method === "POST" && path === "/api/v1/uploads") {
          const length = Number(headers.get("upload-length"));
          const replaced = server.onCreate?.(length);
          if (replaced) return replaced;
          next += 1;
          const id = `u${String(next)}`;
          server.uploads.set(id, {
            length,
            bytes: [],
            offset: 0,
            complete: false,
            blake3: headers.get("stube-blake3"),
          });
          return new Response(null, {
            status: 201,
            headers: {
              location: `/api/v1/uploads/${id}`,
              "upload-offset": "0",
              "upload-complete": "?0",
            },
          });
        }
        const upload = /^\/api\/v1\/uploads\/(\w+)$/.exec(path);
        if (upload) {
          const id = upload[1] ?? "";
          const stored = server.uploads.get(id);
          if (!stored)
            return problem(404, "urn:stube:problem:not-found", "Not found");
          if (method === "HEAD")
            return new Response(null, {
              status: 204,
              headers: {
                "upload-offset": String(stored.offset),
                "upload-complete": stored.complete ? "?1" : "?0",
              },
            });
          if (method === "DELETE") {
            server.uploads.delete(id);
            return new Response(null, { status: 204 });
          }
          if (method === "PATCH") {
            const offset = Number(headers.get("upload-offset"));
            if (offset !== stored.offset)
              return problem(
                409,
                "https://iana.org/assignments/http-problem-types#mismatching-upload-offset",
                "Mismatching upload offset",
                { "expected-offset": stored.offset, "provided-offset": offset },
              );
            server.inFlight += 1;
            server.maxInFlight = Math.max(server.maxInFlight, server.inFlight);
            try {
              // Let other uploads start while this append is "on the wire".
              await new Promise((resolve) => setTimeout(resolve, 1));
              const cut = server.onAppend?.(id, offset);
              if (cut) return cut;
              const body = new Uint8Array(
                await (init.body as Blob).arrayBuffer(),
              );
              stored.bytes.push(body);
              stored.offset += body.length;
              if (headers.get("upload-complete") === "?1") {
                stored.complete = true;
                return Response.json(
                  {
                    upload_id: id,
                    blake3: hashOf(stored.bytes),
                    size: stored.offset,
                  },
                  { status: 201, headers: { "upload-complete": "?1" } },
                );
              }
              return new Response(null, {
                status: 204,
                headers: { "upload-offset": String(stored.offset) },
              });
            } finally {
              server.inFlight -= 1;
            }
          }
        }
        if (method === "POST" && path === "/api/files/v1/files") {
          const body = JSON.parse(init.body as string) as CreatedFile;
          if (body.skip_same) {
            const there = server.files.find(
              (f) => f.parent === body.parent && f.name === body.name,
            );
            if (there?.blob === body.blob)
              return Response.json({
                id: `stube:files:file:${there.name}`,
                name: there.name,
              });
            // The bytes of a hash nobody uploaded are not there to make a file of.
            if (
              ![...server.uploads.values()].some(
                (u) => u.complete && hashOf(u.bytes) === body.blob,
              )
            )
              return problem(404, "urn:stube:problem:not-found", "Not found");
          }
          server.files.push(body);
          return Response.json(
            { id: `stube:files:file:${body.name}`, name: body.name },
            { status: 201 },
          );
        }
        if (method === "POST" && path === "/api/files/v1/folders") {
          const body = JSON.parse(init.body as string) as {
            parent: string;
            name: string;
          };
          const existing = server.folders.find(
            (f) => f.parent === body.parent && f.name === body.name,
          );
          if (existing)
            return problem(
              409,
              "urn:stube:problem:files:name-conflict",
              "A folder with this name exists",
              { existing: existing.id },
            );
          folderNo += 1;
          const id = `stube:files:folder:0190aa00-0000-7000-8000-${String(folderNo).padStart(12, "0")}`;
          server.folders.push({ ...body, id });
          return Response.json(
            { id, kind: "folder", name: body.name },
            { status: 201 },
          );
        }
        return problem(
          404,
          "urn:stube:problem:not-found",
          `no route ${method} ${path}`,
        );
      },
    },
  };
  return server;
}

export function fileOf(name: string, size: number, relativePath = ""): File {
  const file = new File([new Uint8Array(size).fill(7)], name, {
    type: "application/octet-stream",
    lastModified: Date.UTC(2026, 10, 30),
  });
  // jsdom's File lacks it; browsers give a dropped or single picked file an empty one.
  Object.defineProperty(file, "webkitRelativePath", { value: relativePath });
  return file;
}
