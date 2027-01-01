import type { ApiAccess } from "@stube/sdk";
import { pathId } from "../src/api.ts";
import { fileId, folderId, node, problem } from "./fixtures.ts";
import { fakeServer } from "./upload-server.ts";

export const DOCS = node(folderId(3), "Docs");
export const NOTE = fileId(8);

interface Stored {
  name: string;
  text: string;
  version: number;
  parent: string;
}

/** Files' content and create routes over one note, with the server's preconditions. */
export function notes() {
  const uploading = fakeServer();
  const blobs = new Map<string, string>();
  const files = new Map<string, Stored>([
    [
      pathId(NOTE),
      { name: "Route.MD", text: "# Start", version: 1, parent: DOCS.id },
    ],
  ]);
  const answered = new Map<string, () => Response>();
  const state = {
    files,
    puts: [] as { id: string; ifMatch: string; key: string }[],
    creates: [] as string[],
    /** Answers instead of the route; `"lost"` runs the route and drops its reply. */
    fail: undefined as
      ((method: string) => Response | "lost" | undefined) | undefined,
    /** Held until it resolves, before a PUT is applied. */
    hold: undefined as Promise<void> | undefined,
    etags: true,
  };
  const item = (id: string, file: Stored) => ({
    id: `stube:files:file:${id}`,
    kind: "file",
    name: file.name,
    parent: file.parent,
    content_version: file.version,
  });
  const tag = (file: Stored): Record<string, string> =>
    state.etags ? { etag: `"${String(file.version)}"` } : {};
  async function route(
    path: string,
    init: RequestInit,
  ): Promise<Response | undefined> {
    const method = (init.method ?? "GET").toUpperCase();
    const headers = new Headers(init.headers);
    const content = /^\/api\/files\/v1\/files\/([\w-]+)\/content$/.exec(path);
    const create = method === "POST" && path === "/api/files/v1/files";
    if (!content && !create) return undefined;
    if (method === "PUT") await state.hold;
    const failure = method === "GET" ? undefined : state.fail?.(method);
    if (failure instanceof Response) return failure;
    const key = headers.get("idempotency-key") ?? "";
    let reply = answered.get(key);
    if (!reply) {
      if (content) {
        const id = content[1] ?? "";
        const file = files.get(id);
        if (!file)
          return problem(404, "urn:stube:problem:not-found", "Not found");
        if (method === "GET")
          return new Response(file.text, { headers: tag(file) });
        const ifMatch = headers.get("if-match") ?? "";
        state.puts.push({ id, ifMatch, key });
        if (ifMatch !== `"${String(file.version)}"`)
          return problem(
            412,
            "urn:stube:problem:precondition-failed",
            "Precondition failed",
          );
        const { blob } = JSON.parse(init.body as string) as { blob: string };
        file.text = blobs.get(blob) ?? "";
        file.version += 1;
        const body = item(id, file);
        const sent = tag(file);
        reply = () => Response.json(body, { headers: sent });
      } else {
        const body = JSON.parse(init.body as string) as {
          name: string;
          parent: string;
          blob: string;
        };
        state.creates.push(body.name);
        const taken = [...files.values()].some(
          (file) => file.name === body.name,
        );
        const name = taken
          ? body.name.replace(/(\.\w+)$/, " (1)$1")
          : body.name;
        const id = pathId(fileId(20 + files.size));
        const file = {
          name,
          parent: body.parent,
          text: blobs.get(body.blob) ?? "",
          version: 1,
        };
        files.set(id, file);
        const made = item(id, file);
        reply = () => Response.json(made, { status: 201 });
      }
      answered.set(key, reply);
    }
    if (failure === "lost") throw new TypeError("Failed to fetch");
    return reply();
  }
  const upload: ApiAccess["fetch"] = async (path, init = {}) => {
    const response = await uploading.api.fetch(path, init);
    if (init.method === "PATCH" && response.status === 201) {
      const { blake3 } = (await response.clone().json()) as { blake3: string };
      blobs.set(blake3, await (init.body as Blob).text());
    }
    return response;
  };
  return { ...state, state, route, upload };
}
