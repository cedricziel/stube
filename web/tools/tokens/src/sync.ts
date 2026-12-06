/**
 * Source checks of `make tokens-check` (design D19): the imported files equal a fresh import, the
 * hand-written files stay in their lane, and every alias resolves in every theme without cycles.
 */
import { splitHandoff } from "./import.ts";
import {
  aliasTarget,
  checkedThemes,
  flatten,
  HANDWRITTEN_FILES,
  IMPORTED_FILES,
  isObject,
  resolveValue,
  type Sources,
  type TokenGroup,
} from "./model.ts";

const describe = (t: { value: unknown; description?: string } | undefined) =>
  JSON.stringify(t ? [t.value, t.description] : null);

/** One message per imported file that differs from a fresh import, naming its first differing token. */
export function syncErrors(handoff: TokenGroup, sources: Sources): string[] {
  const fresh = splitHandoff(handoff);
  const errors: string[] = [];
  for (const which of ["base", "light", "dark"] as const) {
    if (JSON.stringify(fresh[which]) === JSON.stringify(sources[which]))
      continue;
    const expected = flatten(fresh[which]);
    const committed = flatten(sources[which]);
    const first = [...new Set([...expected.keys(), ...committed.keys()])].find(
      (path) => describe(expected.get(path)) !== describe(committed.get(path)),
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
  const errors: string[] = [];
  for (const which of ["shell", "contrastMore"] as const) {
    const file = `design/tokens/${HANDWRITTEN_FILES[which]}`;
    for (const token of flatten(sources[which]).values()) {
      if (which === "shell" && handoff.has(token.path)) {
        errors.push(`${file}: ${token.path} shadows a handoff token`);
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

/** Every alias target, including those nested in composite values (`shadow.focus-ring`). */
function aliases(value: unknown): string[] {
  const target = aliasTarget(value);
  if (target !== undefined) return [target];
  if (typeof value !== "object" || value === null) return [];
  return Object.values(value).flatMap(aliases);
}

/** One message per alias that names no token or closes a cycle, in light, dark and more-contrast. */
export function roleErrors(sources: Sources): string[] {
  const errors = new Set<string>();
  for (const [theme, tokens] of checkedThemes(sources)) {
    for (const token of tokens.values()) {
      for (const target of aliases(token.value)) {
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
