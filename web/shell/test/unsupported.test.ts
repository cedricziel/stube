import { describe, expect, it } from "vitest";
import { browserSupported } from "../src/unsupported.ts";

describe("unsupported browser", () => {
  it("needs_import_maps", () => {
    expect(browserSupported({ supports: () => false })).toBe(false);
    expect(browserSupported({})).toBe(false);
    expect(browserSupported({ supports: (type) => type === "importmap" })).toBe(
      true,
    );
  });
});
