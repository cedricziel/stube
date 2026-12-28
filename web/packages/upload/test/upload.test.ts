import { type ApiAccess, ProblemError } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import {
  appendAll,
  INSUFFICIENT_STORAGE,
  noSpaceMessage,
} from "../src/index.ts";

const BYTES = new Uint8Array(10).fill(1);

/** An upload resource of 10 bytes; `fail` answers an append in the server's place. */
function server(fail: (offset: number) => Response | null = () => null) {
  let stored = 0;
  const api = {
    fetch: (async (_: string, init: RequestInit) => {
      if (init.method === "HEAD")
        return new Response(null, {
          headers: { "upload-offset": String(stored) },
        });
      const headers = init.headers as Record<string, string>;
      const offset = Number(headers["upload-offset"]);
      const refusal = fail(offset);
      if (refusal) return refusal;
      stored = offset + (await (init.body as Blob).arrayBuffer()).byteLength;
      return headers["upload-complete"] === "?1"
        ? Response.json({ blake3: "done" }, { status: 201 })
        : new Response(null, {
            headers: { "upload-offset": String(stored) },
          });
    }) as ApiAccess["fetch"],
  };
  return api as ApiAccess;
}

const run = (api: ApiAccess, onGone = () => undefined) => {
  const offsets: number[] = [];
  const done = appendAll(api, {
    file: new Blob([BYTES]),
    location: "/api/v1/uploads/1",
    offset: 0,
    chunkSize: 4,
    retries: 2,
    retryDelay: () => 0,
    signal: new AbortController().signal,
    onOffset: (offset) => offsets.push(offset),
    onGone,
  });
  return { done, offsets };
};

const answer = (status: number) =>
  Response.json({ type: "about:blank", title: "no" }, { status });

describe("appendAll", () => {
  it("sends_in_chunks_and_answers_the_blob", async () => {
    const { done, offsets } = run(server());
    await expect(done).resolves.toBe("done");
    expect(offsets).toEqual([4, 8, 10]);
  });

  it("goes_on_from_the_server_offset_after_a_server_error", async () => {
    let failed = false;
    const { done } = run(
      server((offset) => {
        if (offset !== 4 || failed) return null;
        failed = true;
        return answer(503);
      }),
    );
    await expect(done).resolves.toBe("done");
  });

  it("says_an_upload_the_server_dropped_is_gone", async () => {
    const onGone = vi.fn();
    const { done } = run(
      server(() => answer(404)),
      onGone,
    );
    await expect(done).rejects.toBeInstanceOf(ProblemError);
    expect(onGone).toHaveBeenCalledOnce();
  });
});

describe("noSpaceMessage", () => {
  const full = (scope?: string) =>
    new ProblemError(
      {
        type: INSUFFICIENT_STORAGE,
        title: "Insufficient storage",
        ...(scope === undefined ? {} : { scope }),
      },
      new Response(null, { status: 507 }),
    );

  it.each([
    [
      "account",
      "Your storage is full. Delete files for good or ask a household admin for more space.",
    ],
    [
      "household",
      "This household's storage is full. Ask a household admin for more space.",
    ],
    [
      "instance",
      "The server is out of space. Ask whoever runs it to make room.",
    ],
    [
      "new-level",
      "There is no space left for this upload. Ask a household admin.",
    ],
    [
      undefined,
      "There is no space left for this upload. Ask a household admin.",
    ],
  ])("says what is full for scope %s", (scope, words) => {
    expect(noSpaceMessage(full(scope))).toBe(words);
  });
});
