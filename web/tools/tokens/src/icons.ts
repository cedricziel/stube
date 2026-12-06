/**
 * The icon registry (design D19): Stube names mapped to Lucide in `design/icons/icons.json`, plus
 * hand-drawn icons in `design/icons/custom/`, normalized to one stroke style.
 */
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { dartString } from "./dart.ts";
import { readJson, ROOT } from "./model.ts";

export const ICONS_FILE = join(ROOT, "design/icons/icons.json");
export const CUSTOM_DIR = join(ROOT, "design/icons/custom");
const LUCIDE_PACKAGE = fileURLToPath(
  new URL("../node_modules/lucide-static/", import.meta.url),
);
export const LUCIDE_DIR = join(LUCIDE_PACKAGE, "icons");
const LUCIDE_VERSION = String(
  readJson(join(LUCIDE_PACKAGE, "package.json"))["version"],
);

/** Where Lucide's ISC notice must sit: next to every package that ships the icons. */
export const NOTICE_FILES = [
  join(ROOT, "web/packages/tokens/LICENSE-lucide.txt"),
  join(ROOT, "clients/packages/stube_tokens/LICENSE-lucide.txt"),
];

const NAME = /^[a-z][a-z0-9]*(-[a-z0-9]+)*$/;
const ELEMENTS = new Set([
  "g",
  "path",
  "circle",
  "ellipse",
  "line",
  "polyline",
  "polygon",
  "rect",
]);
const ATTRIBUTES = new Set([
  "d",
  "cx",
  "cy",
  "r",
  "rx",
  "ry",
  "x",
  "y",
  "x1",
  "y1",
  "x2",
  "y2",
  "width",
  "height",
  "points",
  "transform",
  "fill",
  "stroke",
  "fill-rule",
  "clip-rule",
  "opacity",
]);
const PAINT = new Set(["none", "currentcolor"]);
const ROOT_ATTRIBUTES =
  'xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"';

/**
 * The icon's children under a fresh root with the Stube stroke style; throws naming `name` when
 * the source is not a 24×24 drawing of basic shapes in `currentColor`.
 */
export function normalizeIcon(svg: string, name: string): string {
  const fail = (why: string): never => {
    throw new Error(`${name}: ${why}`);
  };
  const source = svg
    .replace(/<!--[\s\S]*?-->/g, "")
    .trim()
    .replace(/^<\?xml\b[^>]*\?>\s*/, "");
  const root =
    /^<svg\b([^>]*)>([\s\S]*)<\/svg>$/.exec(source) ??
    fail("not a single <svg> element");
  const [, rootAttributes = "", body = ""] = root;
  if (!/\sviewBox="0 0 24 24"/.test(rootAttributes))
    fail('viewBox must be "0 0 24 24"');

  const children: string[] = [];
  for (const [
    tag,
    closing = "",
    element = "",
    attributes = "",
  ] of body.matchAll(/<(\/?)([^\s/>]+)([^>]*)>/g)) {
    if (!ELEMENTS.has(element)) fail(`<${element}> is not allowed in an icon`);
    if (closing) {
      children.push(tag);
      continue;
    }
    const rest = attributes.replace(/\/\s*$/, "");
    const pairs = [...rest.matchAll(/\s*([^\s=]+)="([^"]*)"/g)];
    if (pairs.map(([text]) => text).join("") !== rest.trimEnd())
      fail(`<${element}> has attributes that are not name="value" pairs`);
    const seen = new Set<string>();
    for (const [, attribute = "", value = ""] of pairs) {
      if (!ATTRIBUTES.has(attribute))
        fail(`attribute ${attribute} is not allowed in an icon`);
      if (seen.has(attribute))
        fail(`attribute ${attribute} appears twice on <${element}>`);
      seen.add(attribute);
      if (/[<&]/.test(value))
        fail(`attribute ${attribute} has a value with < or &`);
      if (
        (attribute === "fill" || attribute === "stroke") &&
        !PAINT.has(value.toLowerCase())
      )
        fail(
          `${attribute}="${value}" is a literal colour; icons use currentColor`,
        );
    }
    const selfClosing = /\/\s*$/.test(attributes);
    children.push(
      `<${element}${pairs.map(([, a = "", v = ""]) => ` ${a}="${v}"`).join("")}${selfClosing ? "/" : ""}>`,
    );
  }
  if (body.replace(/<[^>]*>/g, "").trim() !== "")
    fail("text content is not allowed in an icon");
  return `<svg ${ROOT_ATTRIBUTES}>${children.join("")}</svg>`;
}

export interface IconSet {
  /** Normalized SVG per Stube name, sorted by name. */
  readonly icons: Map<string, string>;
  readonly errors: string[];
}

/** Every icon of `mapping` (Stube name → Lucide name) and of `customDir`, normalized. */
export function buildIcons(
  mapping: Record<string, string>,
  lucideDir = LUCIDE_DIR,
  customDir = CUSTOM_DIR,
): IconSet {
  const errors: string[] = [];
  const sources = new Map<string, string>();
  for (const [name, lucide] of Object.entries(mapping)) {
    const file = join(lucideDir, `${lucide}.svg`);
    if (!NAME.test(lucide) || !existsSync(file)) {
      errors.push(`${name}: Lucide ${LUCIDE_VERSION} has no icon "${lucide}"`);
    } else {
      sources.set(name, readFileSync(file, "utf8"));
    }
  }
  const custom = existsSync(customDir)
    ? readdirSync(customDir).filter((file) => /\.svg$/i.test(file))
    : [];
  for (const file of custom) {
    const name = file.slice(0, -".svg".length);
    if (Object.hasOwn(mapping, name)) {
      errors.push(`${name}: both in icons.json and in design/icons/custom/`);
    } else {
      sources.set(name, readFileSync(join(customDir, file), "utf8"));
    }
  }
  const icons = new Map<string, string>();
  for (const [name, svg] of [...sources].sort(([a], [b]) => (a < b ? -1 : 1))) {
    if (!NAME.test(name)) {
      errors.push(`${name}: icon names are lower-case words joined by hyphens`);
      continue;
    }
    try {
      icons.set(name, normalizeIcon(svg, name));
    } catch (error) {
      errors.push((error as Error).message);
    }
  }
  return { icons, errors };
}

/** The committed icon set; throws listing every error, so generation never drops an icon. */
export function loadIcons(mapping = loadIconMap()): Map<string, string> {
  const { icons, errors } = buildIcons(mapping);
  if (errors.length > 0) throw new Error(errors.join("\n"));
  return icons;
}

export const loadIconMap = (file = ICONS_FILE): Record<string, string> =>
  readJson(file) as Record<string, string>;

/** One message per notice file that is missing or is not Lucide's ISC licence. */
export const noticeErrors = (files = NOTICE_FILES): string[] =>
  files
    .filter((file) => {
      const text = existsSync(file) ? readFileSync(file, "utf8") : "";
      return !(
        text.includes("ISC License") &&
        text.includes("Lucide Icons and Contributors")
      );
    })
    .map((file) => `${file}: Lucide's ISC notice is missing`);

const GENERATED_FROM =
  "Generated by `make tokens` from design/icons/. Do not edit.";

/** `icons.svg`: one `<symbol id="icon-<name>">` per icon, for `<use href="icons.svg#icon-files">`. */
export function renderSprite(icons: Map<string, string>): string {
  const symbols = [...icons].map(([name, svg]) =>
    svg
      .replace(/^<svg xmlns="[^"]*"/, `  <symbol id="icon-${name}"`)
      .replace(/<\/svg>$/, "</symbol>"),
  );
  return `<!-- ${GENERATED_FROM} -->
<svg xmlns="http://www.w3.org/2000/svg">
${symbols.join("\n")}
</svg>
`;
}

/** `icons.ts`: the icon names as a value and as the `IconName` type. */
export const renderIconsTs = (icons: Map<string, string>): string =>
  `// ${GENERATED_FROM}

/** Every icon name of the shared set (design D19), sorted. */
export const ICON_NAMES = [
${[...icons.keys()].map((name) => `  "${name}",\n`).join("")}] as const;

/** A name of the shared icon set. */
export type IconName = (typeof ICON_NAMES)[number];
`;

/** \`stube-sdk\`'s \`icons.rs\`: the names the server accepts in UI metadata. */
export const renderIconsRust = (icons: Map<string, string>): string =>
  `// ${GENERATED_FROM}
//! The shared icon set (design D19): the names a module may give its navigation entries
//! and object summaries.

/// Every icon name, sorted, so [\`contains\`] can search it.
#[rustfmt::skip]
pub const NAMES: &[&str] = &[
${[...icons.keys()].map((name) => `    "${name}",\n`).join("")}];

/// Whether \`name\` is in [\`NAMES\`].
#[must_use]
pub fn contains(name: &str) -> bool {
    NAMES.binary_search(&name).is_ok()
}

#[cfg(test)]
mod tests {
    use super::NAMES;

    #[test]
    fn names_sorted_and_unique() {
        assert!(NAMES.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
`;

/** `icons.g.dart`: the normalized SVG of every icon by name, for the Flutter apps. */
export const renderIconsDart = (icons: Map<string, string>): string =>
  `// ${GENERATED_FROM}
// dart format off

/// The shared icon set (design D19): normalized 24×24 SVG by icon name. Icons
/// draw in \`currentColor\`, so a renderer substitutes the foreground colour.
const Map<String, String> stubeIcons = <String, String>{
${[...icons].map(([name, svg]) => `  '${name}': ${dartString(svg)},\n`).join("")}};
`;
