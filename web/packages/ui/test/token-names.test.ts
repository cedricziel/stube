import { globSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";

const root = resolve(import.meta.dirname, "../../../..");
const read = (...patterns: string[]): string =>
  globSync(patterns, { cwd: root })
    .map((path) => readFileSync(resolve(root, path), "utf8"))
    .join("\n");
const names = (text: string, pattern: RegExp): Set<string> =>
  new Set(Array.from(text.matchAll(pattern), (match) => match[1] ?? ""));

// With what the tokens read themselves, such as `var(--text-scale, 1)`.
const tokens = names(
  read("web/packages/tokens/dist/*.css"),
  /(--[\w-]+)\s*[:,]/g,
);
/** Every folder with components: the shared ones, the shell, the system screens and each module. */
const folders = globSync(
  ["web/packages/*/src", "web/*/src", "server/crates/*/web/src"],
  { cwd: root },
).filter(
  (folder) => globSync(`${folder}/**/*.svelte`, { cwd: root }).length > 0,
);

it("every_folder_with_components_is_checked", () => {
  for (const some of ["web/packages/ui", "web/shell", "web/system"])
    expect(folders).toContain(`${some}/src`);
  expect(folders).toContain("server/crates/stube-photos/web/src");
});

it.each(folders)("every_token_a_component_uses_exists in %s", (folder) => {
  const source = read(
    ...["svelte", "ts", "css", "html"].map((end) => `${folder}/**/*.${end}`),
  );
  // A name that the folder sets itself, in a style or from a script, is no token. Neither is one
  // that a shared script sets on an element of the folder.
  const shared = read("web/packages/ui/src/*.ts");
  const own = names(
    `${source}\n${shared}`,
    /(?:^|[^\w(-])(--[\w-]+)["'`]?\s*[:=,]/gm,
  );
  // `var(--swatch-${name})` names no token yet.
  const used = names(source, /var\((--[\w-]+)\s*[,)]/g);
  expect(
    [...used].filter((name) => !tokens.has(name) && !own.has(name)),
  ).toEqual([]);
});
