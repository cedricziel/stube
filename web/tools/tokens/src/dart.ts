import { cssName, GENERATED } from "./css.ts";
import {
  aliasTarget,
  flatten,
  isObject,
  themeTokens,
  type Sources,
  type Theme,
  type Token,
} from "./model.ts";

/** `surface-raised` → `surfaceRaised`. */
const camel = (name: string): string =>
  name.replace(/-([a-z0-9])/g, (_, c: string) => c.toUpperCase());

/** The Dart name of a token: its CSS name in camelCase (`--space-4` → `space4`). */
function field(path: string): string {
  const name = cssName(path);
  if (!name) throw new Error(`${path} has no CSS name`);
  return camel(name.slice(2));
}

/** A token's last path segment in camelCase (`duration.fast` → `fast`). */
const local = (path: string): string => camel(path.split(".").pop() ?? path);

/** The `StubeFonts` member of a font-family alias (`{font.family.mono}` → `mono`). */
function fontMember(alias: unknown): string {
  const target = aliasTarget(alias);
  if (!target?.startsWith("font.family.")) {
    throw new Error(
      `typography fontFamily ${JSON.stringify(alias)} must alias font.family.*`,
    );
  }
  return local(target);
}

const amount = (v: unknown): number => (v as { value: number }).value;

const num = (value: number): string =>
  Number.isInteger(value) ? `${String(value)}.0` : String(value);

/** A member's doc comment on one line, or nothing. */
const doc = (text: string | undefined): string =>
  text ? `  /// ${text.replace(/\s+/g, " ")}\n` : "";

/** A DTCG sRGB colour as a Dart ARGB `int` literal. */
export function argb(colour: Record<string, unknown>): string {
  const alpha = typeof colour["alpha"] === "number" ? colour["alpha"] : 1;
  const a = Math.round(alpha * 255)
    .toString(16)
    .padStart(2, "0");
  return `0x${(a + String(colour["hex"]).slice(1)).toUpperCase()}`;
}

const inGroup = (tokens: Iterable<Token>, group: string): Token[] =>
  [...tokens].filter((t) => t.path.startsWith(`${group}.`));

function colours(sources: Sources): string {
  const themes = {
    light: inGroup(themeTokens(sources, "light").values(), "color"),
    dark: inGroup(themeTokens(sources, "dark").values(), "color"),
  };
  const roles = themes.light;
  const theme = (which: Theme): string => {
    const args = themes[which].map((t) => {
      if (!isObject(t.value))
        throw new Error(`${which}: ${t.path} is not a colour`);
      return `    ${field(t.path)}: ${argb(t.value)},`;
    });
    const label = which === "light" ? "Day" : "Evening";
    return `  /// The ${label} theme.\n  static const ${which} = StubeColors(\n${args.join("\n")}\n  );`;
  };
  return `/// Colour roles of one theme as ARGB \`int\`s.
final class StubeColors {
  /// Creates a colour set; use [light] or [dark].
  const StubeColors({
${roles.map((t) => `    required this.${field(t.path)},`).join("\n")}
  });

${roles.map((t) => `${doc(t.description)}  final int ${field(t.path)};`).join("\n\n")}

${theme("light")}

${theme("dark")}
}
`;
}

function fonts(base: Map<string, Token>): string {
  const members = inGroup(base.values(), "font.family").map((t) => {
    const [family = "", ...fallback] = t.value as string[];
    const name = local(t.path);
    return `${doc(t.description ?? `The ${name} family.`)}  static const ${name} = '${family}';

  /// Fallback families for [${name}].
  static const ${name}Fallback = [${fallback.map((f) => `'${f}'`).join(", ")}];`;
  });
  return `/// Font families; the apps bundle the same files as the web shell.
abstract final class StubeFonts {
${members.join("\n\n")}
}
`;
}

function text(base: Map<string, Token>): string {
  const px = (d: unknown): string => num(amount(d));
  const styles = inGroup(base.values(), "typography").map((t) => {
    const v = t.value as Record<string, unknown>;
    const family = fontMember(v["fontFamily"]);
    return `${doc(t.description)}  static const ${local(t.path)} = StubeTextStyle(
    fontFamily: StubeFonts.${family},
    fontSize: ${px(v["fontSize"])},
    fontWeight: ${String(v["fontWeight"])},
    letterSpacing: ${px(v["letterSpacing"])},
    height: ${num(Number(v["lineHeight"]))},
  );`;
  });
  return `/// Plain text-style data; \`stube_ui\` turns it into Flutter \`TextStyle\`s.
final class StubeTextStyle {
  /// Creates a text style.
  const StubeTextStyle({
    required this.fontFamily,
    required this.fontSize,
    required this.fontWeight,
    required this.letterSpacing,
    required this.height,
  });

  /// Primary font family, one of [StubeFonts].
  final String fontFamily;

  /// Font size in logical pixels.
  final double fontSize;

  /// Font weight, 100 to 900.
  final int fontWeight;

  /// Letter spacing in logical pixels.
  final double letterSpacing;

  /// Line height as a multiple of [fontSize].
  final double height;
}

/// The type scale.
abstract final class StubeText {
${styles.join("\n\n")}
}
`;
}

const CUBIC = `/// Control points of a cubic Bézier easing curve.
final class StubeCubic {
  /// Creates a curve from its two control points.
  const StubeCubic(this.x1, this.y1, this.x2, this.y2);

  /// First control point, x.
  final double x1;

  /// First control point, y.
  final double y1;

  /// Second control point, x.
  final double x2;

  /// Second control point, y.
  final double y2;
}
`;

interface Constants {
  readonly name: string;
  readonly summary: string;
  readonly groups: readonly string[];
  readonly format: (value: unknown) => string;
  /** Member names: the full CSS-derived name, or the last segment within one group. */
  readonly naming: "full" | "local";
}

function constants(base: Map<string, Token>, spec: Constants): string {
  const name = spec.naming === "full" ? field : local;
  const members = spec.groups.flatMap((group) =>
    inGroup(base.values(), group).map(
      (t) =>
        `${doc(t.description ?? `\`${t.path}\`.`)}  static const ${name(t.path)} = ${spec.format(t.value)};`,
    ),
  );
  return `/// ${spec.summary}\nabstract final class ${spec.name} {\n${members.join("\n\n")}\n}\n`;
}

/** `tokens.g.dart` of `stube_tokens`. */
export function renderDart(sources: Sources): string {
  const base = flatten(sources.base);
  return [
    `// ${GENERATED}\n// dart format off\n`,
    colours(sources),
    fonts(base),
    text(base),
    constants(base, {
      name: "StubeDimensions",
      summary: "Spacing, radii and sizes in logical pixels.",
      groups: ["space", "radius", "size"],
      naming: "full",
      format: (v) => num(amount(v)),
    }),
    constants(base, {
      name: "StubeDurations",
      summary: "Motion durations.",
      groups: ["duration"],
      naming: "local",
      format: (v) => `Duration(milliseconds: ${String(amount(v))})`,
    }),
    CUBIC,
    constants(base, {
      name: "StubeEasings",
      summary: "Easing curves.",
      groups: ["easing"],
      naming: "local",
      format: (v) => `StubeCubic(${(v as number[]).join(", ")})`,
    }),
    constants(base, {
      name: "StubeLayers",
      summary: "Stacking order.",
      groups: ["layer"],
      naming: "local",
      format: String,
    }),
    constants(base, {
      name: "StubeOpacity",
      summary: "Opacities.",
      groups: ["opacity"],
      naming: "local",
      format: String,
    }),
  ].join("\n");
}
