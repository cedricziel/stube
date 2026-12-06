import { cssName, GENERATED } from "./css.ts";
import { formatValue } from "./format.ts";
import { isObject, themeTokens, type Sources, type Theme } from "./model.ts";

/** Every custom property of a theme (without `--`) with its value, aliases resolved. */
export function resolvedValues(
  sources: Sources,
  theme: Theme,
): Record<string, string> {
  const tokens = themeTokens(sources, theme);
  const resolve = (path: string, seen: readonly string[]): string => {
    const token = tokens.get(path);
    if (!token) throw new Error(`${theme}: alias {${path}} names no token`);
    if (seen.includes(path))
      throw new Error(`${theme}: alias cycle ${[...seen, path].join(" → ")}`);
    return formatValue(token.value, (target) =>
      resolve(target, [...seen, path]),
    );
  };
  const values: Record<string, string> = {};
  for (const path of tokens.keys()) {
    const name = cssName(path);
    if (!name) continue;
    values[name.slice(2)] = resolve(path, []);
    const value = tokens.get(path)?.value;
    if (isObject(value) && "letterSpacing" in value)
      values[`${name.slice(2)}-tracking`] = formatValue(
        value["letterSpacing"],
        (target) => resolve(target, []),
      );
  }
  return values;
}

/** `tokens.ts`: the resolved value of every role per theme. */
export function renderTokensTs(sources: Sources): string {
  const tokens = {
    light: resolvedValues(sources, "light"),
    dark: resolvedValues(sources, "dark"),
  };
  return `// ${GENERATED}
export const tokens = ${JSON.stringify(tokens, null, 2)} as const;

export type Theme = keyof typeof tokens;
export type TokenName = keyof (typeof tokens)["light"];
`;
}
