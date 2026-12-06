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
