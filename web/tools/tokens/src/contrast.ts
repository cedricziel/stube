/**
 * WCAG 2.x contrast check over `design/tokens/contrast-pairs.json` (design D19): every text and
 * ground pair named in a handoff `$description`, in every theme.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { rgbChannels } from "./format.ts";
import {
  checkedThemes,
  resolveValue,
  TOKENS_DIR,
  type Sources,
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

function colour(value: unknown): Colour {
  const space = (value as { colorSpace?: unknown }).colorSpace;
  if (space !== "srgb")
    throw new Error(`colour ${JSON.stringify(value)} is not srgb`);
  const [r, g, b] = rgbChannels(value);
  const alpha = (value as { alpha?: unknown }).alpha;
  return {
    rgb: [r / 255, g / 255, b / 255],
    alpha: typeof alpha === "number" ? alpha : 1,
  };
}

const channel = (c: number): number =>
  c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;

const luminance = ([r, g, b]: Rgb): number =>
  0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);

/** WCAG 2.x contrast of `fg` drawn over the opaque `bg` (a translucent `fg` is composited). */
export function contrastRatio(fgValue: unknown, bgValue: unknown): number {
  const fg = colour(fgValue);
  const bg = colour(bgValue);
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

/** One message per pair below its minimum, naming the theme, the pair and the ratio. */
export function checkContrast(
  sources: Sources,
  pairs: ContrastPairs = loadPairs(),
): string[] {
  const failures: string[] = [];
  for (const [theme, tokens] of checkedThemes(sources)) {
    const value = (role: string): unknown =>
      role.startsWith("#")
        ? { colorSpace: "srgb", hex: role }
        : resolveValue(tokens, `color.${role}`);
    for (const pair of pairs.pairs) {
      for (const bg of pair.bg) {
        const where = `${theme}: ${pair.fg} on ${bg}`;
        // The pairs file is hand-edited JSON: a bad kind must fail, not skip the pair.
        const min = (MINIMUM as Record<string, number | undefined>)[pair.kind];
        if (min === undefined) {
          failures.push(`${where}: unknown kind ${JSON.stringify(pair.kind)}`);
          continue;
        }
        let ratio: number;
        try {
          ratio = contrastRatio(value(pair.fg), value(bg));
        } catch (error) {
          failures.push(`${where}: ${(error as Error).message}`);
          continue;
        }
        if (ratio < min) {
          const shown = (Math.floor(ratio * 100) / 100).toFixed(2);
          failures.push(`${where} is ${shown}:1, needs ${String(min)}:1`);
        }
      }
    }
  }
  return failures;
}
