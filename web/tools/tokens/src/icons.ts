/**
 * The icon registry (design D19): Stube names mapped to Lucide in `design/icons/icons.json`, plus
 * hand-drawn icons in `design/icons/custom/`, normalized to one stroke style.
 */
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { ROOT } from "./model.ts";

export const ICONS_FILE = join(ROOT, "design/icons/icons.json");
export const CUSTOM_DIR = join(ROOT, "design/icons/custom");
const LUCIDE_PACKAGE = fileURLToPath(
  new URL("../node_modules/lucide-static/", import.meta.url),
);
export const LUCIDE_DIR = join(LUCIDE_PACKAGE, "icons");
const LUCIDE_VERSION = (
  JSON.parse(readFileSync(join(LUCIDE_PACKAGE, "package.json"), "utf8")) as {
    version: string;
  }
).version;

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
const PAINT = new Set(["none", "currentColor"]);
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
  const source = svg.replace(/<!--[\s\S]*?-->/g, "").trim();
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
    for (const [, attribute = "", value = ""] of pairs) {
      if (!ATTRIBUTES.has(attribute))
        fail(`attribute ${attribute} is not allowed in an icon`);
      if ((attribute === "fill" || attribute === "stroke") && !PAINT.has(value))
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
    ? readdirSync(customDir).filter((file) => file.endsWith(".svg"))
    : [];
  for (const file of custom) {
    const name = basename(file, ".svg");
    if (name in mapping) {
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

export const loadIconMap = (file = ICONS_FILE): Record<string, string> =>
  JSON.parse(readFileSync(file, "utf8")) as Record<string, string>;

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
