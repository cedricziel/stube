/**
 * WCAG 2.x contrast check over `design/tokens/contrast-pairs.json` (design D19): every text and
 * ground pair named in a handoff `$description`, in every theme.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import {
  flatten,
  resolveValue,
  themeTokens,
  TOKENS_DIR,
  type Sources,
  type Token,
} from "./model.ts";

export interface ContrastPair {
  /** A colour role (`ink`) or a literal hex for fixed glyphs (`#ffffff`). */
  readonly fg: string;
  readonly bg: readonly string[];
  /** Text needs 4.5:1; borders, focus rings and marks need 3:1. */
  readonly kind: "text" | "non-text";
}

export interface ContrastPairs {
  readonly pairs: readonly ContrastPair[];
}

const MINIMUM = { text: 4.5, "non-text": 3 } as const;

type Rgb = readonly [number, number, number];

interface Colour {
  readonly rgb: Rgb;
  readonly alpha: number;
}

function colour(value: unknown, name: string): Colour {
  const v = value as { hex?: unknown; alpha?: unknown };
  if (typeof v.hex !== "string") throw new Error(`${name} is not a colour`);
  const rgb = [1, 3, 5].map(
    (i) => parseInt(String(v.hex).slice(i, i + 2), 16) / 255,
  );
  return {
    rgb: rgb as unknown as Rgb,
    alpha: typeof v.alpha === "number" ? v.alpha : 1,
  };
}

const channel = (c: number): number =>
  c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;

const luminance = ([r, g, b]: Rgb): number =>
  0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);

/** WCAG 2.x contrast of `fg` drawn over the opaque `bg` (a translucent `fg` is composited). */
export function contrastRatio(fgValue: unknown, bgValue: unknown): number {
  const fg = colour(fgValue, "foreground");
  const bg = colour(bgValue, "background");
  if (bg.alpha !== 1) throw new Error("background must be opaque");
  const shown = fg.rgb.map(
    (c, i) => c * fg.alpha + (bg.rgb[i] ?? 0) * (1 - fg.alpha),
  );
  const [l1, l2] = [luminance(shown as unknown as Rgb), luminance(bg.rgb)].sort(
    (a, b) => b - a,
  );
  return ((l1 ?? 0) + 0.05) / ((l2 ?? 0) + 0.05);
}

export const loadPairs = (): ContrastPairs =>
  JSON.parse(
    readFileSync(join(TOKENS_DIR, "contrast-pairs.json"), "utf8"),
  ) as ContrastPairs;

/** Every theme the check covers: light, dark and, when overrides exist, both with more contrast. */
function themes(sources: Sources): Map<string, Map<string, Token>> {
  const result = new Map([
    ["light", themeTokens(sources, "light")],
    ["dark", themeTokens(sources, "dark")],
  ]);
  const more = flatten(sources.contrastMore);
  if (more.size > 0) {
    for (const theme of ["light", "dark"] as const) {
      result.set(
        `${theme} more-contrast`,
        new Map([...themeTokens(sources, theme), ...more]),
      );
    }
  }
  return result;
}

/** One message per pair below its minimum, naming the theme, the pair and the ratio. */
export function checkContrast(
  sources: Sources,
  pairs: ContrastPairs = loadPairs(),
): string[] {
  const failures: string[] = [];
  for (const [theme, tokens] of themes(sources)) {
    const value = (role: string): unknown =>
      role.startsWith("#")
        ? { hex: role }
        : resolveValue(tokens, `color.${role}`);
    for (const pair of pairs.pairs) {
      for (const bg of pair.bg) {
        const ratio = contrastRatio(value(pair.fg), value(bg));
        const min = MINIMUM[pair.kind];
        if (ratio < min) {
          const shown = (Math.floor(ratio * 100) / 100).toFixed(2);
          failures.push(
            `${theme}: ${pair.fg} on ${bg} is ${shown}:1, needs ${String(min)}:1`,
          );
        }
      }
    }
  }
  return failures;
}
