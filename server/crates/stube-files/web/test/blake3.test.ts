import { Blob as NodeBlob } from "node:buffer";
import { describe, expect, it } from "vitest";
import { blake3Hex } from "../src/blake3.ts";

// jsdom's Blob has no `stream()`; Node's does.
const blobOf = (bytes: Uint8Array<ArrayBuffer>): Blob =>
  new NodeBlob([bytes]) as unknown as Blob;

describe("blake3Hex", () => {
  it("reports_the_bytes_it_has_read", async () => {
    const read: number[] = [];
    await blake3Hex(blobOf(new Uint8Array(4096)), (bytes) => read.push(bytes));
    expect(read.at(-1)).toBe(4096);
  });

  it("hashes_like_the_reference", async () => {
    // Test vectors of the BLAKE3 reference implementation: input byte i is i % 251.
    expect(await blake3Hex(blobOf(new Uint8Array(0)))).toBe(
      "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
    );
    const bytes = Uint8Array.from({ length: 1025 }, (_, i) => i % 251);
    expect(await blake3Hex(blobOf(bytes))).toBe(
      "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
    );
  });
});
