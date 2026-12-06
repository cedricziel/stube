import { afterEach, describe, expect, it, vi } from "vitest";
import { hashInWorker } from "../src/hash.ts";
import { fileOf } from "./upload-server.ts";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("hashInWorker", () => {
  it("refused_worker_uploads_without_hash", async () => {
    vi.stubGlobal(
      "Worker",
      vi.fn(() => {
        throw new DOMException("blocked by policy", "SecurityError");
      }),
    );
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    await expect(
      hashInWorker(fileOf("a.bin", 1), new AbortController().signal),
    ).resolves.toBeNull();
  });
});
