import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const PACKAGE = new URL("../../", import.meta.url);
const read = (path: string): string => readFileSync(new URL(path, PACKAGE), "utf8");

/** `hostPolicyTemplate` of `lib/src/host_page.dart`, so the page is checked against the one policy. */
function policyTemplate(): string {
  const source = read("lib/src/host_page.dart");
  // Adjacent string literals up to the statement's own semicolon, which the policy's contain.
  const body = /const hostPolicyTemplate =\s*((?:"[^"]*"\s*)+);/.exec(source)![1]!;
  return [...body.matchAll(/"([^"]*)"/g)].map((m) => m[1]).join("");
}

const hash = (script: string): string =>
  `'sha256-${createHash("sha256").update(script).digest("base64")}'`;

/** JSON that cannot close or open a tag inside the element holding it. */
const inline = (json: string): string => json.replaceAll("<", "\\u003c");

export interface HostPageInput {
  readonly bridge: string;
  readonly importMap: Readonly<Record<string, string>>;
  readonly config: Readonly<Record<string, unknown>>;
}

/** The page `HostPage.render` builds, from the same template; `golden.test.ts` keeps the two equal. */
export function renderHostPage(input: HostPageInput): { html: string; policy: string } {
  const map = inline(JSON.stringify({ imports: input.importMap }));
  const policy = policyTemplate().replace("{scripts}", `'self' ${hash(map)} ${hash(input.bridge)}`);
  const parts: Record<string, string> = {
    csp: policy,
    importMap: map,
    config: inline(JSON.stringify(input.config)),
    bridge: input.bridge,
  };
  const html = read("assets/host/host.html").replace(/\{\{(\w+)\}\}/g, (all, name: string) => parts[name] ?? all);
  return { html, policy };
}

export const hostScript = (): string => read("assets/host/host.js");
