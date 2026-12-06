import { describe, expect, it } from "vitest";
import { uuidv7 } from "../src/context/uuid.ts";

describe("uuidv7", () => {
  it("encodes_time_version_and_variant", () => {
    const id = uuidv7(0x0190aa000000, new Uint8Array(10).fill(0xff));
    expect(id).toBe("0190aa00-0000-7fff-bfff-ffffffffffff");
  });

  it("sorts_by_time", () => {
    expect(uuidv7(1000) < uuidv7(2000)).toBe(true);
  });
});
