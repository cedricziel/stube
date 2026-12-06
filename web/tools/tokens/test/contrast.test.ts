import { describe, expect, it } from "vitest";
import {
  checkContrast,
  contrastRatio,
  type ContrastPairs,
} from "../src/contrast.ts";
import { sources } from "./sources.ts";

const hex = (h: string) => ({ colorSpace: "srgb", hex: h });

describe("contrast", () => {
  it("computes_wcag_ratio", () => {
    expect(contrastRatio(hex("#000000"), hex("#ffffff"))).toBeCloseTo(21, 5);
    expect(contrastRatio(hex("#777777"), hex("#ffffff"))).toBeCloseTo(4.48, 2);
  });

  it("fails_text_pair_below_4_5", () => {
    const base = sources();
    const dark = base.dark as { color: Record<string, unknown> };
    // ink-muted on surface-sunken at about 3.9:1 in the dark theme.
    const weak = {
      ...base,
      dark: {
        ...dark,
        color: { ...dark.color, "ink-muted": { $value: hex("#6f665c") } },
      },
    };
    const pairs: ContrastPairs = {
      pairs: [{ fg: "ink-muted", bg: ["surface-sunken"], kind: "text" }],
    };
    const failures = checkContrast(weak, pairs);
    expect(failures).toHaveLength(1);
    expect(failures[0]).toMatch(
      /dark: ink-muted on surface-sunken is 3\.\d+:1, needs 4\.5:1/,
    );
  });

  it("fails_focus_ring_below_3", () => {
    const base = sources();
    const light = base.light as { color: Record<string, unknown> };
    const faint = {
      ...base,
      light: {
        ...light,
        color: { ...light.color, focus: { $value: hex("#a8c9c4") } },
      },
    };
    const pairs: ContrastPairs = {
      pairs: [
        { fg: "focus", bg: ["surface", "accent-soft"], kind: "non-text" },
      ],
    };
    const failures = checkContrast(faint, pairs);
    expect(failures.join("\n")).toMatch(
      /light: focus on accent-soft is 1\.\d+:1, needs 3:1/,
    );
  });

  it("committed_pairs_pass", () => {
    expect(checkContrast(sources())).toEqual([]);
  });

  it("reports_bad_pairs_instead_of_passing_or_crashing", () => {
    const pairs = {
      pairs: [
        { fg: "ink", bg: ["surface"], kind: "txt" },
        { fg: "ink", bg: ["surface-raisd"], kind: "text" },
        { fg: "ink", bg: ["scrim"], kind: "text" },
      ],
    } as unknown as ContrastPairs;
    const failures = checkContrast(sources(), pairs);
    expect(failures).toContain('light: ink on surface: unknown kind "txt"');
    expect(failures).toContain(
      "light: ink on surface-raisd: {color.surface-raisd} names no token",
    );
    expect(failures).toContain(
      "light: ink on scrim: background must be opaque",
    );
  });

  it("refuses_non_srgb_colour", () => {
    expect(() =>
      contrastRatio(
        { colorSpace: "display-p3", hex: "#000000" },
        hex("#ffffff"),
      ),
    ).toThrow(/srgb/);
  });
});
