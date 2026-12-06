/** Fixture responses for `createTestContext({ api })`. */
export const json = (
  body: unknown,
  status = 200,
  headers: Record<string, string> = {},
) =>
  new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });

export const problem = (
  status: number,
  type: string,
  title: string,
  extra: Record<string, unknown> = {},
) =>
  new Response(JSON.stringify({ type, title, status, ...extra }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });
