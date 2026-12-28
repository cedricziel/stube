import { fakeHome, problem } from "./upload-fake.ts";

export const HASH = "a".repeat(64);

export interface Call {
  readonly route: string;
  readonly key: string | null;
  readonly body: unknown;
}

/**
 * The home of `fakeHome` with uploads, lookup, files and albums behind it. `answer` takes a call
 * in the server's place; `found` is what the lookup knows.
 */
export function fakeServer(
  state: Parameters<typeof fakeHome>[0] = {},
): ReturnType<typeof make> {
  return make(state);
}

function make(state: Parameters<typeof fakeHome>[0]) {
  const home = fakeHome(state);
  const calls: Call[] = [];
  const found: Record<string, string> = {};
  const answer: {
    on: (call: Call) => Response | Promise<Response | null> | null;
    /** Whether a created file shows up in the lookup at once. */
    indexes: boolean;
  } = { on: () => null, indexes: true };
  let uploads = 0;
  const fetch = async (
    path: string,
    init: RequestInit = {},
  ): Promise<Response> => {
    const headers = new Headers(init.headers);
    const call: Call = {
      route: `${init.method ?? "GET"} ${new URL(path, "http://test").pathname}`,
      key: headers.get("idempotency-key"),
      body:
        typeof init.body === "string"
          ? (JSON.parse(init.body) as unknown)
          : undefined,
    };
    calls.push(call);
    const taken = await answer.on(call);
    if (taken) return taken;
    if (call.route === "POST /api/photos/v1/assets/lookup")
      return Response.json({ found });
    if (call.route === "POST /api/v1/uploads")
      return new Response(null, {
        status: 201,
        headers: { location: `/api/v1/uploads/${String((uploads += 1))}` },
      });
    if (call.route.startsWith("PATCH "))
      return Response.json({ blake3: HASH }, { status: 201 });
    if (call.route.startsWith("DELETE "))
      return new Response(null, { status: 204 });
    if (call.route === "POST /api/files/v1/files") {
      if (answer.indexes) found[HASH] = "stube:photos:asset:new";
      return Response.json({ id: "stube:files:file:new" }, { status: 201 });
    }
    if (call.route.startsWith("POST /api/photos/v1/albums/"))
      return Response.json({
        added: (call.body as { assets: string[] }).assets,
        skipped: [],
      });
    return home.api.fetch(path, init);
  };
  return {
    api: { fetch } as typeof home.api,
    calls,
    found,
    answer,
    routes: (start: string) =>
      calls.filter((call) => call.route.startsWith(start)),
    problem,
  };
}
