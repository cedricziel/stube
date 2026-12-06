import { describe, expect, it } from "vitest";
import { satisfiesContract } from "../src/loader/loader.ts";

describe("contract ranges", () => {
  it("caret_range_admits_same_major_at_or_above", () => {
    expect(satisfiesContract("^1", "1.0.0")).toBe(true);
    expect(satisfiesContract("^1.2", "1.3.0")).toBe(true);
    expect(satisfiesContract("^1.2", "1.1.9")).toBe(false);
    expect(satisfiesContract("^1.2.3", "1.2.2")).toBe(false);
    expect(satisfiesContract("^2", "1.0.0")).toBe(false);
    expect(satisfiesContract(">=1", "1.0.0")).toBe(false);
  });

  it("zero_major_needs_the_same_minor", () => {
    expect(satisfiesContract("^0.2", "0.2.5")).toBe(true);
    expect(satisfiesContract("^0.2", "0.3.0")).toBe(false);
  });
});
