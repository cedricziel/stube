import { ProblemError } from "@stube/sdk";

/** Returns an OK response; throws its problem, or an `Error` naming `what` without one. */
export async function expectOk(
  response: Response,
  what: string,
): Promise<Response> {
  if (response.ok) return response;
  throw (
    (await ProblemError.fromResponse(response)) ??
    new Error(`${what} answered ${String(response.status)}`)
  );
}

/** A thrown value's message, for showing to the person. */
export const errorMessage = (error: unknown): string =>
  error instanceof Error ? error.message : String(error);
