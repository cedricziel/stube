import { ProblemError } from "@stube/sdk";
import { expect, test } from "vitest";
import { tooOldToRepeat, unanswered } from "../src/retry.ts";

const problem = (status: number) =>
  new ProblemError({}, new Response(null, { status }));

test("only an answer that settles a save ends it", () => {
  for (const error of [
    new TypeError("Failed to fetch"),
    ...[408, 409, 425, 429, 500, 502, 503, 504].map(problem),
  ])
    expect(unanswered(error)).toBe(true);
  for (const status of [400, 401, 403, 404, 412, 413, 422, 507])
    expect(unanswered(problem(status))).toBe(false);
});

test("a save is repeated for less than a day", () => {
  const hour = 60 * 60 * 1000;
  const now = 1_800_000_000_000;
  expect(tooOldToRepeat(now - 22 * hour, now)).toBe(false);
  expect(tooOldToRepeat(now - 24 * hour, now)).toBe(true);
});
