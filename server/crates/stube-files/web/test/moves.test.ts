import { ProblemError } from "@stube/sdk";
import { afterEach, expect, it, vi } from "vitest";
import { eachInParallel } from "../src/moves.ts";

const refused = (status: number) =>
  new ProblemError(
    { status, title: "Refused" },
    new Response(null, { status }),
  );

afterEach(() => {
  vi.useRealTimers();
});

it("a_long_selection_waits_when_the_server_asks_for_fewer_requests", async () => {
  vi.useFakeTimers();
  let left = 10;
  const done: number[] = [];
  const run = eachInParallel(
    Array.from({ length: 30 }, (_, i) => i),
    async (item) => {
      await Promise.resolve();
      if (item === 5) throw refused(403);
      if (left === 0) throw refused(429);
      left -= 1;
      done.push(item);
    },
    new AbortController().signal,
  );
  await vi.advanceTimersByTimeAsync(4000);
  expect(done).toHaveLength(10);

  left = 100;
  await vi.advanceTimersByTimeAsync(4000);

  expect((await run).map(({ item }) => item)).toEqual([5]);
  expect(new Set(done).size).toBe(29);
});

it("a_closed_window_ends_the_wait", async () => {
  const window = new AbortController();
  const run = eachInParallel(
    [1],
    () => Promise.reject(refused(429)),
    window.signal,
  );
  setTimeout(() => {
    window.abort();
  }, 10);
  await run;
});
