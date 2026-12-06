import { describe, expect, it } from "vitest";
import { navTarget } from "../src/focus.ts";

describe("navTarget", () => {
  const wrap = { orientation: "vertical", wrap: true } as const;

  it("enters_an_unfocused_list_at_the_matching_end", () => {
    expect(navTarget("ArrowUp", -1, 3, wrap)).toBe(2);
    expect(navTarget("ArrowDown", -1, 3, wrap)).toBe(0);
    expect(navTarget("ArrowUp", -1, 3, { ...wrap, wrap: false })).toBe(2);
  });

  it("wraps_or_stops_at_the_ends", () => {
    expect(navTarget("ArrowDown", 2, 3, wrap)).toBe(0);
    expect(navTarget("ArrowDown", 2, 3, { ...wrap, wrap: false })).toBe(2);
    expect(navTarget("ArrowRight", 0, 3, wrap)).toBeUndefined();
  });
});
