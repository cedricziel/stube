import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** The repository root, with a trailing slash. */
export const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));

/** The build-source directory, `design/tokens/`. */
export const TOKENS_DIR = join(ROOT, "design/tokens");

/** The build-source files that `make tokens-import` derives from the handoff. */
export const IMPORTED_FILES = {
  base: "base.tokens.json",
  light: "semantic.light.tokens.json",
  dark: "semantic.dark.tokens.json",
} as const;

/** A DTCG group or file: tokens (objects with `$value`) and nested groups. */
export type TokenGroup = Record<string, unknown>;

export interface Token {
  readonly path: string;
  readonly value: unknown;
  readonly description?: string;
}

/** The build sources in `design/tokens/` (design D19). */
export interface Sources {
  readonly base: TokenGroup;
  readonly light: TokenGroup;
  readonly dark: TokenGroup;
  /** Overrides for `prefers-contrast: more`, on top of either scheme. */
  readonly contrastMore: TokenGroup;
}

export type Theme = "light" | "dark";

export const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether a token value contains an alias anywhere (`shadow.focus-ring` does). */
export const hasAlias = (value: unknown): boolean =>
  aliasTarget(value) !== undefined ||
  (typeof value === "object" &&
    value !== null &&
    Object.values(value).some(hasAlias));

/** `{color.surface}` → `color.surface`, or undefined when `value` is not an alias. */
export const aliasTarget = (value: unknown): string | undefined =>
  typeof value === "string" ? /^\{([^{}]+)\}$/.exec(value)?.[1] : undefined;

const readJson = (file: string): TokenGroup =>
  JSON.parse(readFileSync(file, "utf8")) as TokenGroup;

/** Like `readJson`, but an absent file is an empty group. */
const readOptional = (file: string): TokenGroup =>
  existsSync(file) ? readJson(file) : {};

export function loadSources(dir: string): Sources {
  return {
    base: readJson(join(dir, IMPORTED_FILES.base)),
    light: readJson(join(dir, IMPORTED_FILES.light)),
    dark: readJson(join(dir, IMPORTED_FILES.dark)),
    contrastMore: readOptional(join(dir, "semantic.contrast-more.tokens.json")),
  };
}

/** Every token of a group by dotted path, in document order. */
export function flatten(group: TokenGroup, prefix = ""): Map<string, Token> {
  const tokens = new Map<string, Token>();
  for (const [key, node] of Object.entries(group)) {
    if (key.startsWith("$") || !isObject(node)) continue;
    const path = prefix + key;
    if ("$value" in node) {
      const description = node["$description"];
      tokens.set(path, {
        path,
        value: node["$value"],
        ...(typeof description === "string" ? { description } : {}),
      });
    } else {
      for (const [p, t] of flatten(node, `${path}.`)) tokens.set(p, t);
    }
  }
  return tokens;
}

/** The tokens of one theme: base plus that theme's semantic values. */
export function themeTokens(
  sources: Sources,
  theme: Theme,
): Map<string, Token> {
  return new Map([...flatten(sources.base), ...flatten(sources[theme])]);
}

/** A token's value with every whole-value alias followed; fails on a missing target or a cycle. */
export function resolveValue(
  tokens: Map<string, Token>,
  path: string,
  seen: readonly string[] = [],
): unknown {
  if (seen.includes(path)) {
    throw new Error(`alias cycle ${[...seen, path].join(" → ")}`);
  }
  const token = tokens.get(path);
  if (!token) throw new Error(`{${path}} names no token`);
  const target = aliasTarget(token.value);
  return target === undefined
    ? token.value
    : resolveValue(tokens, target, [...seen, path]);
}
