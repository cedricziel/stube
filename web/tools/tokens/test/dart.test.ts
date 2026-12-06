import { describe, expect, it } from "vitest";
import { argb, renderDart } from "../src/dart.ts";
import { sources } from "./sources.ts";

describe("stube_tokens", () => {
  const dart = renderDart(sources());

  it("hex_becomes_argb_int", () => {
    expect(argb({ colorSpace: "srgb", hex: "#1b6b62" })).toBe("0xFF1B6B62");
    expect(argb({ colorSpace: "srgb", hex: "#26211c", alpha: 0.122 })).toBe(
      "0x1F26211C",
    );
    const light = dart.slice(
      dart.indexOf("static const light"),
      dart.indexOf("static const dark"),
    );
    expect(light).toContain("accent: 0xFF1B6B62,");
    expect(light).toContain("surfaceRaised: 0xFFFFFFFF,");
    expect(light).toContain("appFiles: 0xFF1B6B62,");
    expect(dart.slice(dart.indexOf("static const dark"))).toContain(
      "accent: 0xFF72C6B8,",
    );
  });

  it("dimensions_durations_and_curves", () => {
    expect(dart).toContain("static const space4 = 16.0;");
    expect(dart).toContain("static const titlebar = 40.0;");
    expect(dart).toContain("static const fast = Duration(milliseconds: 120);");
    expect(dart).toContain("static const standard = StubeCubic(0.2, 0, 0, 1);");
    expect(dart).toContain("static const sans = 'Atkinson Hyperlegible Next';");
    expect(dart).toMatch(
      /static const body = StubeTextStyle\(\s*fontFamily: StubeFonts\.sans,\s*fontSize: 15\.0,/,
    );
  });
});

describe("stube_tokens refuses sources it cannot express", () => {
  const base = sources();
  const withBase = (extra: Record<string, unknown>) => ({
    ...base,
    base: { ...base.base, ...extra },
  });

  it("refuses_units_other_than_px_and_ms", () => {
    expect(() =>
      renderDart(
        withBase({ space: { "4": { $value: { value: 1, unit: "rem" } } } }),
      ),
    ).toThrow(/rem/);
    expect(() =>
      renderDart(
        withBase({
          duration: { slow: { $value: { value: 0.32, unit: "s" } } },
        }),
      ),
    ).toThrow(/ms/);
  });

  it("documents_tokens_without_description", () => {
    const light = base.light as { color: Record<string, unknown> };
    const dark = base.dark as { color: Record<string, unknown> };
    const role = { $value: { colorSpace: "srgb", hex: "#000000" } };
    const dart = renderDart({
      ...base,
      light: { ...light, color: { ...light.color, extra: role } },
      dark: { ...dark, color: { ...dark.color, extra: role } },
    });
    expect(dart).toContain("  /// `color.extra`.\n  final int extra;");
  });

  it("refuses_role_missing_in_dark", () => {
    const light = base.light as { color: Record<string, unknown> };
    const role = { $value: { colorSpace: "srgb", hex: "#000000" } };
    expect(() =>
      renderDart({
        ...base,
        light: { ...light, color: { ...light.color, extra: role } },
      }),
    ).toThrow(/color\.extra.*dark/);
  });

  it("accepts_single_string_font_family_and_escapes_quotes", () => {
    const dart = renderDart(
      withBase({
        font: {
          family: {
            sans: { $value: "Foo's $Sans" },
            mono: { $value: ["Mono"] },
          },
        },
      }),
    );
    expect(dart).toContain(String.raw`static const sans = 'Foo\'s \$Sans';`);
    expect(dart).toContain("static const sansFallback = <String>[];");
  });

  it("refuses_reserved_word_names", () => {
    expect(() =>
      renderDart(withBase({ easing: { default: { $value: [0, 0, 1, 1] } } })),
    ).toThrow(/default/);
  });

  it("opacity_is_always_double", () => {
    expect(
      renderDart(withBase({ opacity: { full: { $value: 1 } } })),
    ).toContain("static const full = 1.0;");
  });
});
