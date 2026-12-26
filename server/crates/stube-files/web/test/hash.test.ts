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

  it("passes_on_how_much_the_worker_has_read", async () => {
    vi.stubGlobal(
      "Worker",
      class {
        onmessage: ((event: { data: unknown }) => void) | null = null;
        onerror: unknown = null;
        postMessage(): void {
          this.onmessage?.({ data: 1 });
          this.onmessage?.({ data: 4 });
          this.onmessage?.({ data: "abc" });
        }
        terminate = vi.fn();
      },
    );
    const read: number[] = [];
    await expect(
      hashInWorker(
        fileOf("a.bin", 4),
        new AbortController().signal,
        (fraction) => read.push(fraction),
      ),
    ).resolves.toBe("abc");
    expect(read).toEqual([0.25, 1]);
  });
});
