import { mount } from "@stube/system/admin";
import { createTestContext } from "@stube/sdk/testing";
import { createApi } from "../../src/context/api.ts";

/**
 * Admin at `route` over the shell's own request code: the module test context has no step-up.
 * A change `needsStepUp` names is refused until the person confirms; `answer` says what they do in
 * the "Confirm it's you" dialog. `reply` answers every other request.
 */
export function openAdminWithStepUp(options: {
  route: string;
  needsStepUp: (body: { role: string }) => boolean;
  answer: () => boolean;
  reply: (method: string) => Response;
}) {
  const sent: unknown[] = [];
  const asked: string[] = [];
  let fresh = false;
  const server = (path: string, init: RequestInit = {}) => {
    const method = init.method ?? "GET";
    // Members reads the household too, for its name field.
    if (method === "GET" && path.endsWith("/api/v1/household"))
      return Promise.resolve(
        Response.json({ id: "h", name: "Home" }, { headers: { etag: '"1"' } }),
      );
    if (method === "GET") return Promise.resolve(options.reply(method));
    const body = JSON.parse(init.body as string) as { role: string };
    if (options.needsStepUp(body) && !fresh)
      return Promise.resolve(
        Response.json(
          {
            type: "urn:stube:problem:step-up-required",
            title: "Recent authentication required",
          },
          {
            status: 401,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );
    sent.push([path, body]);
    return Promise.resolve(options.reply(method));
  };
  const ctx = createTestContext({
    module: { id: "system:admin", version: "0.0.0" },
    route: options.route,
    session: { role: "owner" },
  });
  Object.assign(ctx, {
    api: createApi({
      origin: "https://stube.test",
      fetch: server,
      csrfToken: () => "csrf",
      newKey: () => `"${crypto.randomUUID()}"`,
      reauth: (purpose) => {
        asked.push(purpose);
        fresh = options.answer();
        return Promise.resolve(fresh);
      },
      moduleIds: () => [],
    }),
  });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  return { handle: mount(el, ctx), sent, asked };
}
