/**
 * Source checks of `make tokens-check` (design D19): the imported files equal a fresh import, the
 * hand-written files stay in their lane, and every alias resolves in every theme without cycles.
 */
import { splitHandoff } from "./import.ts";
import {
  aliasTarget,
  aliasTargets,
  checkedThemes,
  flatten,
  HANDWRITTEN_FILES,
  IMPORTED_FILES,
  isObject,
  resolveValue,
  type Sources,
  type TokenGroup,
} from "./model.ts";

/** Every token's full JSON (with its inherited `$type`) by dotted path. */
function rawTokens(
  group: TokenGroup,
  prefix = "",
  type?: unknown,
): Map<string, string> {
  const tokens = new Map<string, string>();
  const groupType = group["$type"] ?? type;
  for (const [key, node] of Object.entries(group)) {
    if (key.startsWith("$") || !isObject(node)) continue;
    if ("$value" in node) {
      tokens.set(prefix + key, JSON.stringify({ $type: groupType, ...node }));
    } else {
      for (const [p, t] of rawTokens(node, `${prefix}${key}.`, groupType))
        tokens.set(p, t);
    }
  }
  return tokens;
}

/** One message per imported file that differs from a fresh import, naming its first differing token. */
export function syncErrors(handoff: TokenGroup, sources: Sources): string[] {
  const fresh = splitHandoff(handoff);
  const errors: string[] = [];
  for (const which of ["base", "light", "dark"] as const) {
    if (JSON.stringify(fresh[which]) === JSON.stringify(sources[which]))
      continue;
    const expected = rawTokens(fresh[which]);
    const committed = rawTokens(sources[which]);
    const first = [...new Set([...expected.keys(), ...committed.keys()])].find(
      (path) => expected.get(path) !== committed.get(path),
    );
    errors.push(
      `design/tokens/${IMPORTED_FILES[which]}: ${first ?? "group properties"} differs from docs/design/tokens.json; run make tokens-import`,
    );
  }
  return errors;
}

const isDimension = (value: unknown): boolean =>
  isObject(value) &&
  typeof value["value"] === "number" &&
  typeof value["unit"] === "string";

/** Hand-written files define no handoff name (overrides excepted) and hold only aliases, dimensions or numbers. */
export function handwrittenErrors(sources: Sources): string[] {
  const handoff = new Set(
    [sources.base, sources.light, sources.dark].flatMap((g) => [
      ...flatten(g).keys(),
    ]),
  );
  const shell = new Set(flatten(sources.shell).keys());
  const errors: string[] = [];
  for (const which of ["shell", "contrastMore"] as const) {
    const file = `design/tokens/${HANDWRITTEN_FILES[which]}`;
    for (const token of flatten(sources[which]).values()) {
      if (which === "shell" && handoff.has(token.path)) {
        errors.push(`${file}: ${token.path} shadows a handoff token`);
      }
      if (
        which === "contrastMore" &&
        !handoff.has(token.path) &&
        !shell.has(token.path)
      ) {
        errors.push(`${file}: ${token.path} overrides no token`);
      }
      const plain =
        aliasTarget(token.value) !== undefined || isDimension(token.value);
      if (!plain && typeof token.value !== "number") {
        errors.push(
          `${file}: ${token.path} must alias a token or be a dimension`,
        );
      }
    }
  }
  return errors;
}

/** One message per alias that names no token or closes a cycle, in light, dark and more-contrast. */
export function roleErrors(sources: Sources): string[] {
  const errors = new Set<string>();
  // Themed roles need a value in both themes, or one theme falls back to the other's.
  const light = new Set(flatten(sources.light).keys());
  const dark = new Set(flatten(sources.dark).keys());
  for (const path of light) {
    if (!dark.has(path))
      errors.add(`dark: ${path} has a light value but no dark value`);
  }
  for (const path of dark) {
    if (!light.has(path))
      errors.add(`light: ${path} has a dark value but no light value`);
  }
  for (const [theme, tokens] of checkedThemes(sources)) {
    for (const token of tokens.values()) {
      for (const target of aliasTargets(token.value)) {
        try {
          resolveValue(tokens, target, [token.path]);
        } catch (error) {
          errors.add(`${theme}: ${token.path}: ${(error as Error).message}`);
        }
      }
    }
  }
  return [...errors];
}
