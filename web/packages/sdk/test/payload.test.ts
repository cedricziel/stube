import { describe, expect, it } from "vitest";
import {
  isGlobalId,
  parseObjectPayload,
  serializeObjectPayload,
  type ObjectPayload,
} from "@stube/sdk";

const ID = "stube:files:file:0190a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10";
const payload = (items: ObjectPayload["items"]): ObjectPayload => ({
  v: 1,
  items,
  source: { module: "files", window: "w_0190a4f2-7c1e-7b3a-9f00-4d2c1a7e5b11" },
});
const file = {
  id: ID,
  type: "files/file",
  title: "IMG_0001.jpg",
  mime: "image/jpeg",
};

describe("isGlobalId", () => {
  it("accepts_v7_and_refuses_other_forms", () => {
    expect(isGlobalId(ID)).toBe(true);
    expect(isGlobalId(ID.toUpperCase())).toBe(false);
    expect(
      isGlobalId("stube:files:file:0190a4f2-7c1e-4b3a-9f00-4d2c1a7e5b10"),
    ).toBe(false);
    expect(
      isGlobalId("stube:Files:file:0190a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"),
    ).toBe(false);
    expect(isGlobalId(`${ID}:x`)).toBe(false);
  });
});

describe("object payload", () => {
  it("round_trips", () => {
    const sent = payload([file]);
    expect(parseObjectPayload(serializeObjectPayload(sent))).toEqual(sent);
  });

  it("rejects_type_mismatch", () => {
    const text = JSON.stringify(payload([{ ...file, type: "photos/photo" }]));
    expect(() => parseObjectPayload(text)).toThrow(
      /does not match type photos\/photo/,
    );
  });

  it("rejects_more_than_1000_items", () => {
    const text = JSON.stringify(
      payload(Array.from({ length: 1001 }, () => file)),
    );
    expect(() => parseObjectPayload(text)).toThrow(/1 to 1000 items/);
    expect(() => parseObjectPayload(JSON.stringify(payload([])))).toThrow(
      /1 to 1000 items/,
    );
  });

  it("rejects_over_256_kib", () => {
    const text = JSON.stringify(
      payload([{ ...file, title: "é".repeat(140 * 1024) }]),
    );
    expect(() => parseObjectPayload(text)).toThrow(/256 KiB/);
    expect(() =>
      serializeObjectPayload(JSON.parse(text) as ObjectPayload),
    ).toThrow(/256 KiB/);
  });

  it("rejects_unknown_version", () => {
    const text = JSON.stringify({ ...payload([file]), v: 2 });
    expect(() => parseObjectPayload(text)).toThrow(/version 2/);
  });

  it("absent_optional_fields_may_be_undefined", () => {
    const sent = payload([{ ...file, title: undefined } as never]);
    expect(JSON.parse(serializeObjectPayload(sent))).not.toHaveProperty(
      "items.0.title",
    );
  });

  it("rejects_malformed_items", () => {
    expect(() => parseObjectPayload("not json")).toThrow(/not JSON/);
    expect(() =>
      parseObjectPayload(JSON.stringify(payload([{ ...file, id: "x" }]))),
    ).toThrow(/not a global id/);
    expect(() =>
      parseObjectPayload(
        JSON.stringify(payload([{ ...file, title: 3 } as never])),
      ),
    ).toThrow(/title/);
  });
});
