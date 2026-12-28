import { ProblemError } from "@stube/sdk";

/**
 * Whether nobody knows if the request that ended in `error` was carried out, or still is.
 * A form then sends only the same request again, with the same `Idempotency-Key`.
 */
export function unanswered(error: unknown): boolean {
  if (!(error instanceof ProblemError)) return true;
  const { status } = error;
  // 409: the first request still runs. 507: nothing fits any more, which is an answer.
  return (
    [408, 409, 425, 429].includes(status) || (status >= 500 && status !== 507)
  );
}

/** A server forgets a repeated request after a day. This leaves time for delivery. */
const REPEATS = 23 * 60 * 60 * 1000;

/** Whether a request first sent at `started` could be carried out twice when repeated. */
export const tooOldToRepeat = (started: number, now = Date.now()) =>
  now - started > REPEATS;
