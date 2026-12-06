import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** The repository root, with a trailing slash. */
export const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));

/** The build-source directory, `design/tokens/`. */
export const TOKENS_DIR = join(ROOT, "design/tokens");

/** The design handoff, the only place design values are edited. */
export const HANDOFF_FILE = join(ROOT, "docs/design/tokens.json");

/** The build-source files that `make tokens-import` derives from the handoff. */
export const IMPORTED_FILES = {
  base: "base.tokens.json",
  light: "semantic.light.tokens.json",
  dark: "semantic.dark.tokens.json",
} as const;

/** Hand-written build sources (design D19). */
export const HANDWRITTEN_FILES = {
  shell: "shell.tokens.json",
  contrastMore: "semantic.contrast-more.tokens.json",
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
  /** Hand-written shell roles, theme-independent like `base`. */
  readonly shell: TokenGroup;
  /** Overrides for `prefers-contrast: more`, on top of either scheme. */
  readonly contrastMore: TokenGroup;
}

export type Theme = "light" | "dark";

export const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether a token value contains an alias anywhere (`shadow.focus-ring` does). */
export const hasAlias = (value: unknown): boolean =>
  aliasTargets(value).length > 0;

/** Every alias target in a value, including those nested in composites (`shadow.focus-ring`). */
export function aliasTargets(value: unknown): string[] {
  const target = aliasTarget(value);
  if (target !== undefined) return [target];
  if (typeof value !== "object" || value === null) return [];
  return Object.values(value).flatMap(aliasTargets);
}

/** `{color.surface}` → `color.surface`, or undefined when `value` is not an alias. */
export const aliasTarget = (value: unknown): string | undefined =>
  typeof value === "string" ? /^\{([^{}]+)\}$/.exec(value)?.[1] : undefined;

export const readJson = (file: string): TokenGroup =>
  JSON.parse(readFileSync(file, "utf8")) as TokenGroup;

/** Like `readJson`, but an absent file is an empty group. */
const readOptional = (file: string): TokenGroup =>
  existsSync(file) ? readJson(file) : {};

export function loadSources(dir: string): Sources {
  return {
    base: readJson(join(dir, IMPORTED_FILES.base)),
    light: readJson(join(dir, IMPORTED_FILES.light)),
    dark: readJson(join(dir, IMPORTED_FILES.dark)),
    shell: readJson(join(dir, HANDWRITTEN_FILES.shell)),
    contrastMore: readOptional(join(dir, HANDWRITTEN_FILES.contrastMore)),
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

/** The theme-independent tokens: the imported base plus the hand-written shell roles. */
export const baseTokens = (sources: Sources): Map<string, Token> =>
  new Map([...flatten(sources.base), ...flatten(sources.shell)]);

/** The tokens of one theme: base, shell and that theme's semantic values. */
export function themeTokens(
  sources: Sources,
  theme: Theme,
): Map<string, Token> {
  return new Map([...baseTokens(sources), ...flatten(sources[theme])]);
}

/** Every theme the checks cover: light and dark, each also with the more-contrast overrides. */
export function checkedThemes(
  sources: Sources,
): Map<string, Map<string, Token>> {
  const themes = new Map<string, Map<string, Token>>();
  const more = flatten(sources.contrastMore);
  for (const theme of ["light", "dark"] as const) {
    const tokens = themeTokens(sources, theme);
    themes.set(theme, tokens);
    if (more.size > 0) {
      themes.set(`${theme} more-contrast`, new Map([...tokens, ...more]));
    }
  }
  return themes;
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
