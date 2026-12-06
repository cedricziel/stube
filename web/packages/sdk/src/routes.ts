/**
 * Client routes (design D3, route conventions): `ClientSurface` patterns and deep links are
 * module-qualified (`/files/folder/{id}`); inside a window, paths are module-relative.
 */

const NAME = "\\{([a-z_][a-z0-9_]*)\\}";
const PARAM = new RegExp(`^${NAME}$`);
const PARAMS = new RegExp(NAME, "g");

/** The segments of an absolute path, ignoring one trailing slash; null for a relative path. */
const segments = (path: string): string[] | null =>
  path.startsWith("/")
    ? path
        .replace(/(.)\/$/, "$1")
        .split("/")
        .slice(1)
    : null;

/** Fills every `{name}` of `pattern`, percent-encoding each value as a path segment. */
export function fillRoute(
  pattern: string,
  params: Readonly<Record<string, string>>,
): string {
  return pattern.replace(PARAMS, (_, name: string) => {
    const value = params[name];
    if (value === undefined) throw new Error(`no value for {${name}}`);
    if (value === "" || value === "." || value === "..")
      throw new Error(`{${name}} cannot be ${JSON.stringify(value)}`);
    // `:` and `@` are valid in a path segment, so global ids stay readable.
    return encodeURIComponent(value).replace(/%3A/g, ":").replace(/%40/g, "@");
  });
}

export interface RouteMatch {
  readonly pattern: string;
  readonly params: Readonly<Record<string, string>>;
}

function matchOne(pattern: string, path: string): RouteMatch | null {
  const want = segments(pattern);
  const have = segments(path);
  if (!want || want.length !== have?.length) return null;
  const params: Record<string, string> = {};
  for (const [i, segment] of want.entries()) {
    const value = have[i] ?? "";
    const name = PARAM.exec(segment)?.[1];
    if (name === undefined) {
      if (segment !== value) return null;
    } else {
      if (value === "") return null;
      try {
        params[name] = decodeURIComponent(value);
      } catch {
        return null;
      }
    }
  }
  return { pattern, params };
}

/** The first of `patterns` that matches `path` (no query or fragment), with its parameters. */
export function matchRoute(
  patterns: readonly string[],
  path: string,
): RouteMatch | null {
  for (const pattern of patterns) {
    const match = matchOne(pattern, path);
    if (match) return match;
  }
  return null;
}

/** `/files/folder/x` → `/folder/x` and `/files` → `/` for module `files`; null outside it. */
export function toModulePath(moduleId: string, path: string): string | null {
  const prefix = `/${moduleId}`;
  if (path === prefix) return "/";
  return path.startsWith(`${prefix}/`) ? path.slice(prefix.length) : null;
}

/** The inverse of `toModulePath`: `/` → `/files`, `/folder/x` → `/files/folder/x`. */
export const toQualifiedPath = (moduleId: string, path: string): string =>
  path === "/" ? `/${moduleId}` : `/${moduleId}${path}`;
