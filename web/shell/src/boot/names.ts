import type { Manifest, NavEntry } from "./types.ts";

/** The entry's name for `locale`, looked up from the whole tag to its first part. */
function nameFor(nav: NavEntry, locale: string): string {
  const names = new Map(
    Object.entries(nav.names ?? {}).map(([tag, name]) => [
      tag.toLowerCase(),
      name,
    ]),
  );
  const parts = locale.toLowerCase().split("-");
  for (; parts.length > 0; parts.pop()) {
    const name = names.get(parts.join("-"));
    if (name) return name;
  }
  return nav.name;
}

/** The manifest with its apps named in `locale`, where they have such a name. */
export const inLanguage = (manifest: Manifest, locale: string): Manifest => ({
  ...manifest,
  modules: manifest.modules.map((module) => {
    const { nav } = module.surface;
    return nav
      ? {
          ...module,
          surface: {
            ...module.surface,
            nav: { ...nav, name: nameFor(nav, locale) },
          },
        }
      : module;
  }),
});
