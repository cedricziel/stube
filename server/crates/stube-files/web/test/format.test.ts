import { describe, expect, it } from "vitest";
import { Formats, sortNodes } from "../src/format.ts";
import { fileId, node } from "./fixtures.ts";

const formats = new Formats("en", "UTC");

describe("format", () => {
  it("modified_sorts_by_time_not_text", () => {
    const later = node(fileId(1), "later", {
      modified_at: "2024-05-01T10:00:00.250Z",
    });
    const earlier = node(fileId(2), "earlier", {
      modified_at: "2024-05-01T12:00:00+02:00",
    });
    expect(
      sortNodes([later, earlier], "modified", false, formats.collator).map(
        (n) => n.name,
      ),
    ).toEqual(["earlier", "later"]);
  });

  it("sizes_round_up_to_the_next_unit", () => {
    expect(formats.size(999_960)).toBe("1 MB");
    expect(formats.size(512)).toBe("512 bytes");
  });
});
