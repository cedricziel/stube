import { readFileSync, statSync } from "node:fs";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, join, normalize } from "node:path";

export const ROOT = new URL("../../../../../", import.meta.url).pathname;
export const SHELL_DIST = join(ROOT, "web/shell/dist");
export const FILES_DIST = join(ROOT, "server/crates/stube-files/web/dist");

export const CSRF_TOKEN = "csrf-token-of-the-synthetic-session";

export const SESSION = {
  account_id: "stube:core:account:0190c1c2-0000-7000-8000-000000000001",
  household_id: "stube:core:household:0190c1c2-0000-7000-8000-000000000002",
  display_name: "Sam Synthetic",
  role: "owner",
  scopes: ["files:read", "files:write", "core:read"],
  csrf_token: CSRF_TOKEN,
  admin: null,
  idle_expires_at: "2099-01-01T00:00:00Z",
};

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
};

export interface Recorded {
  readonly method: string;
  readonly path: string;
  readonly headers: IncomingMessage["headers"];
  readonly body: string;
  readonly status: number;
}

/** What the synthetic API answers. `drop` closes the connection with no answer, as a lost response does; `until` holds the answer back. */
export interface Answer {
  status?: number;
  body?: unknown;
  headers?: Record<string, string>;
  type?: string;
  drop?: boolean;
  until?: Promise<unknown>;
}

export interface Api {
  (request: { method: string; path: string; body: string; headers: IncomingMessage["headers"] }): Answer | undefined;
}

export interface Backend {
  readonly origin: string;
  readonly requests: Recorded[];
  close(): Promise<void>;
}

/** Serves a file below `dist`, refusing paths that leave it. */
function serveFile(dist: string, rest: string, response: ServerResponse, record: (status: number) => void): boolean {
  const file = normalize(join(dist, decodeURIComponent(rest)));
  if (!file.startsWith(dist + "/")) return false;
  try {
    if (!statSync(file).isFile()) return false;
  } catch {
    return false;
  }
  record(200);
  response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
  response.end(readFileSync(file));
  return true;
}

/**
 * A same-origin stand-in for the Stube server: the real built shell assets and Files bundle, the
 * host page as the app loads it (no response headers), a synthetic session and `api`. It applies
 * the gateway's CSRF rule to unsafe requests: `Sec-Fetch-Site: same-origin` (or an equal `Origin`)
 * and the session's `X-Stube-CSRF` token.
 */
export async function startBackend(options: {
  hostPage: string;
  api: Api;
  /** The `Content-Security-Policy` of the desktop, which is then served for every `/app` path too. */
  desktopPolicy?: string;
  /** A fixed port, for a page a person opens. */
  port?: number;
}): Promise<Backend> {
  const requests: Recorded[] = [];
  const server: Server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on("data", (chunk: Buffer) => chunks.push(chunk));
    request.on("end", async () => {
      const { pathname } = new URL(request.url ?? "/", "http://stube.test");
      const path = request.url ?? "/";
      const method = request.method ?? "GET";
      const body = Buffer.concat(chunks).toString();
      const finish = (
        status: number,
        payload: unknown,
        type = "application/json",
        headers: Record<string, string> = {},
      ): void => {
        requests.push({ method, path, headers: request.headers, body, status });
        response.writeHead(status, { "content-type": type, ...headers });
        response.end(typeof payload === "string" || Buffer.isBuffer(payload) ? payload : JSON.stringify(payload));
      };

      if (pathname === "/__host") return finish(200, options.hostPage, "text/html; charset=utf-8");
      if (pathname === "/" || (options.desktopPolicy && pathname.startsWith("/app/")))
        return finish(200, readFileSync(join(SHELL_DIST, "index.html"), "utf8"), "text/html; charset=utf-8", {
          ...(options.desktopPolicy ? { "content-security-policy": options.desktopPolicy } : {}),
        });
      if (pathname.startsWith("/assets/") && serveFile(SHELL_DIST, pathname.slice(1), response, (status) => requests.push({ method, path, headers: request.headers, body, status }))) return;
      if (pathname.startsWith("/ui/modules/files/") && serveFile(FILES_DIST, pathname.slice("/ui/modules/files/".length), response, (status) => requests.push({ method, path, headers: request.headers, body, status })))
        return;
      if (pathname === "/bff/session") return finish(200, SESSION);

      if (method !== "GET" && method !== "HEAD") {
        const site = request.headers["sec-fetch-site"];
        const here = site === undefined ? request.headers.origin === `http://${request.headers.host}` : site === "same-origin";
        if (!here || request.headers["x-stube-csrf"] !== CSRF_TOKEN)
          return finish(403, { type: "urn:stube:problem:web:csrf-failed", title: "CSRF check failed", status: 403 }, "application/problem+json");
      }
      const answer = options.api({ method, path, body, headers: request.headers });
      if (answer?.drop) {
        requests.push({ method, path, headers: request.headers, body, status: 0 });
        return void request.socket.destroy();
      }
      if (answer) {
        await answer.until;
        return finish(answer.status ?? 200, answer.body ?? {}, answer.type, answer.headers);
      }
      finish(404, { type: "urn:stube:problem:not-found", title: "Not found", status: 404 }, "application/problem+json");
    });
  });
  await new Promise<void>((resolve) => server.listen(options.port ?? 0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return {
    origin: `http://127.0.0.1:${String(port)}`,
    requests,
    close: () => new Promise((resolve) => server.close(() => resolve())),
  };
}
