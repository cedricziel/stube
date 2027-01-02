import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import type { Browser, BrowserContext, Page } from "playwright";
import { expect } from "vitest";
import type { Answer, Api } from "./backend.ts";

/** One signed-in member of a live server, as `scripts/live-server.py` records them. */
export interface LivePerson {
  readonly session: {
    readonly account_id: string;
    readonly household_id: string;
    readonly display_name: string;
    readonly role: string;
    readonly scopes: readonly string[];
    readonly csrf_token: string;
  };
  readonly cookies: Record<string, string>;
  readonly hub: { readonly access_token: string; readonly scope: string };
  readonly agent: { readonly access_token: string; readonly scope: string };
}

export interface Live extends LivePerson {
  readonly origin: string;
  readonly other?: LivePerson;
  readonly third?: LivePerson;
}

export function readLive(): Live | undefined {
  const file = process.env["STUBE_LIVE"];
  return file
    ? (JSON.parse(readFileSync(file, "utf8")) as Live)
    : undefined;
}

export const at = (live: Live | undefined, path: string): string =>
  `${live?.origin ?? ""}${path}`;

/** One REST request with a member's Hub token. A mutation gets a fresh key. */
export async function rest(
  live: Live | undefined,
  person: LivePerson | undefined,
  method: string,
  path: string,
  body?: unknown,
  headers: Record<string, string> = {},
): Promise<any> {
  const mutation = method !== "GET" && method !== "HEAD";
  const response = await fetch(at(live, path), {
    method,
    headers: {
      authorization: `Bearer ${person?.hub.access_token ?? ""}`,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...(mutation ? { "idempotency-key": JSON.stringify(randomUUID()) } : {}),
      ...headers,
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const text = await response.text();
  const type = response.headers.get("content-type");
  const answer = type?.includes("json") ? JSON.parse(text) : text;
  expect(response.status, `${method} ${path}: ${text}`).toBeLessThan(300);
  return answer;
}

function parseRpc(text: string): any {
  const data = text.startsWith("{")
    ? text
    : (/^data: ?(\{.*)$/m.exec(text)?.[1] ?? "{}");
  return JSON.parse(data);
}

/** An MCP tools/call or other request with a member's assistant token. */
export async function mcpCall(
  live: Live | undefined,
  person: LivePerson | undefined,
  params: Record<string, unknown>,
  extra: Record<string, unknown> = {},
): Promise<any> {
  const response = await fetch(at(live, "/mcp"), {
    method: "POST",
    headers: {
      authorization: `Bearer ${person?.agent.access_token ?? ""}`,
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": "2026-07-28",
      "mcp-method": "tools/call",
      "mcp-name": String(params["name"]),
    },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "tools/call",
      params: {
        ...params,
        ...extra,
        _meta: {
          "io.modelcontextprotocol/protocolVersion": "2026-07-28",
          "io.modelcontextprotocol/clientCapabilities": {
            elicitation: { form: {} },
          },
        },
      },
    }),
  });
  const { result } = parseRpc(await response.text()) as { result?: any };
  expect(result).toBeDefined();
  return result;
}

/** A tool call result as structured content; a refused call fails the test. */
export async function tool(
  live: Live | undefined,
  person: LivePerson | undefined,
  name: string,
  args: Record<string, unknown>,
): Promise<any> {
  const result = await mcpCall(live, person, { name, arguments: args });
  expect(result.isError ?? false, JSON.stringify(result)).toBe(false);
  return result.structuredContent;
}

/** Passes what Hub's host page asks to the real server, with the member's Hub token. */
export function forward(
  live: Live | undefined,
  person: LivePerson | undefined,
): Api {
  return ({ method, path, body, headers }): Answer | undefined => {
    if (!path.startsWith("/api/")) return undefined;
    const answer: Answer = {};
    const sent: Record<string, string> = {
      authorization: `Bearer ${person?.hub.access_token ?? ""}`,
    };
    for (const [name, value] of Object.entries(headers))
      if (
        typeof value === "string" &&
        /^(accept|content-type|idempotency-key|if-.*|range|upload-.*)$/.test(
          name,
        )
      )
        sent[name] = value;
    const pass = async (): Promise<void> => {
      const response = await fetch(at(live, path), {
        method,
        headers: sent,
        ...(body ? { body } : {}),
      });
      answer.status = response.status;
      answer.body = await response.text();
      answer.type =
        response.headers.get("content-type") ?? "text/plain";
      const chosen = [...response.headers].filter(([name]) =>
        /^(etag|location|upload-.*|cache-control|retry-after)$/.test(name),
      );
      answer.headers = Object.fromEntries(
        chosen.map(([name, value]) => [
          name,
          value.replace(live?.origin ?? "", ""),
        ]),
      );
    };
    answer.until = pass();
    return answer;
  };
}

/** A member's real web shell, signed in with their cookie. */
export async function openShell(
  browser: Browser,
  live: Live | undefined,
  person: LivePerson,
  path = "/",
): Promise<{
  context: BrowserContext;
  page: Page;
  errors: string[];
  close: () => Promise<void>;
}> {
  const context = await browser.newContext({
    viewport: { width: 1100, height: 900 },
  });
  const url = (live?.origin ?? "").replace("http:", "https:");
  await context.addCookies(
    Object.entries(person.cookies).map(([name, value]) => ({
      name,
      value,
      url,
      secure: true,
    })),
  );
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(at(live, path));
  return { context, page, errors, close: () => context.close() };
}
