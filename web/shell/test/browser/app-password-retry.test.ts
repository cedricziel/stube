import { createTestContext } from "@stube/sdk/testing";
import { mount } from "@stube/system/settings";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import { createApi } from "../../src/context/api.ts";

const HOME = "stube:core:household:00000000-0000-7000-8000-000000000002";

/** Settings over the shell's own request code: the module test context has no step-up. */
it("a_lost_reply_after_step_up_leaves_one_password", async () => {
  const stored = new Map<string, unknown>();
  const passwords: Record<string, unknown>[] = [];
  let fresh = false;
  let lose = 3;
  /** The server: it answers a repeated key with the stored answer, refusals included. */
  const server = async (path: string, init: RequestInit = {}) => {
    const { pathname } = new URL(path, "https://stube.test");
    if (pathname === "/.well-known/stube")
      return Response.json({
        public_url: "https://home.example",
        modules: [{ id: "calendar", protocols: ["caldav"] }],
      });
    if (pathname === "/api/v1/me") return Response.json({ username: "ada" });
    if (init.method !== "POST")
      return Response.json({ items: passwords, next_cursor: null });
    const key = new Headers(init.headers).get("Idempotency-Key") ?? "";
    if (!stored.has(key)) {
      if (fresh) {
        const id = `ap-${String(passwords.length + 1)}`;
        const row = {
          id,
          household_id: HOME,
          prefix: "stube_app_Xy",
          created_at: "2026-12-28T08:00:00Z",
          last_used_at: null,
          ...(JSON.parse(init.body as string) as object),
        };
        passwords.push(row);
        stored.set(key, { ...row, password: `value of ${id}` });
      } else stored.set(key, null);
    }
    const answer = stored.get(key);
    if (answer === null)
      return Response.json(
        { type: "urn:stube:problem:step-up-required", title: "Sign in again" },
        {
          status: 401,
          headers: { "content-type": "application/problem+json" },
        },
      );
    if (lose-- > 0) throw new TypeError("Failed to fetch");
    return Promise.resolve(Response.json(answer, { status: 201 }));
  };
  const ctx = createTestContext({
    module: { id: "system:settings", version: "0.0.0" },
    route: "/app-passwords?connect=calendar",
  });
  Object.assign(ctx, {
    api: createApi({
      origin: "https://stube.test",
      fetch: server,
      csrfToken: () => "csrf",
      newKey: () => `"${crypto.randomUUID()}"`,
      reauth: () => {
        fresh = true;
        return Promise.resolve(true);
      },
      moduleIds: () => ["calendar"],
    }),
  });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  const handle = await mount(el, ctx);
  try {
    await page.getByRole("button", { name: "Create app password" }).click();
    const dialog = page.getByRole("dialog");
    const create = dialog.getByRole("button", { name: "Create", exact: true });
    await dialog.getByRole("textbox").fill("New phone");
    await create.click();
    await expect.element(dialog.getByRole("alert")).toBeVisible();
    await create.click();
    await expect.element(dialog.getByText(/^value of/)).toBeVisible();
    expect(passwords).toHaveLength(1);
  } finally {
    await handle.unmount();
  }
});
