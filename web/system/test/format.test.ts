import { describe, expect, it } from "vitest";
import { bytes } from "../src/format.ts";

const session = { locale: "en" } as Parameters<typeof bytes>[0];

describe("bytes", () => {
  it("rounds_up_into_the_next_unit", () => {
    expect(bytes(session, 999_960_000)).toBe("1 GB");
  });

  it("keeps_one_decimal", () => {
    expect(bytes(session, 3_450_000_000)).toBe("3.5 GB");
  });
});
