// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import { createAccount } from "../src/context/account.ts";
import { createApi } from "../src/context/api.ts";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type":
        status < 400 ? "application/json" : "application/problem+json",
    },
  });

function account(
  answer: (path: string, init: RequestInit) => Response,
  mayLeave = () => Promise.resolve(true),
  windowStorage: Storage = sessionStorage,
  forget = () => Promise.resolve(true),
) {
  const fetch = vi.fn((path: string, init: RequestInit = {}) =>
    Promise.resolve(answer(path, init)),
  );
  const reload = vi.fn();
  const assign = vi.fn();
  const api = createApi({
    origin: "https://stube.test",
    fetch,
    csrfToken: () => "csrf",
    newKey: () => "key-1",
    reauth: () => Promise.resolve(false),
    moduleIds: () => [],
  });
  return {
    account: createAccount({
      api,
      reload,
      assign,
      unsaved: () => Promise.resolve({ here: 0, elsewhere: 0 }),
      forget,
      mayLeave,
      windowStorage,
    }),
    fetch,
    reload,
    assign,
  };
}

const A = "stube:core:household:a";
const B = "stube:core:household:b";

describe("account menu", () => {
  it("lists_households_with_the_current_one", async () => {
    const { account: acc, fetch } = account(() =>
      json({
        items: [
          { id: A, name: "Ziel", role: "owner", current: true },
          { id: B, name: "Garden club", role: "member", current: false },
        ],
        next_cursor: null,
      }),
    );
    expect(await acc.households()).toEqual([
      { id: A, name: "Ziel", role: "owner", current: true },
      { id: B, name: "Garden club", role: "member", current: false },
    ]);
    expect(fetch).toHaveBeenCalledWith(
      "/api/v1/me/households",
      expect.objectContaining({ method: "GET" }),
    );
  });

  it("a_window_that_refuses_to_close_keeps_the_page", async () => {
    const {
      account: acc,
      fetch,
      reload,
      assign,
    } = account(
      () => json({ household_id: B }),
      () => Promise.resolve(false),
    );
    await acc.switchTo(B);
    await acc.signOut();
    expect(fetch).not.toHaveBeenCalled();
    expect(reload).not.toHaveBeenCalled();
    expect(assign).not.toHaveBeenCalled();
  });

  describe("signing out everywhere", () => {
    /** What happened, in order, when the windows give these answers and requests this status. */
    async function everywhere(
      windows: boolean[],
      { logout = 204, first = () => Promise.resolve() } = {},
    ) {
      const order: string[] = [];
      const { account: acc, assign } = account(
        (path) => {
          order.push(path);
          return logout === 204
            ? new Response(null, { status: 204 })
            : json({ title: "Try again later", status: logout }, logout);
        },
        () => {
          order.push("windows");
          return Promise.resolve(windows.shift() ?? false);
        },
        sessionStorage,
        () => {
          order.push("forget");
          return Promise.resolve(true);
        },
      );
      const done = acc.signOut({
        forget: true,
        first: async () => {
          order.push("sessions");
          await first();
        },
      });
      await done.catch(() => order.push("failed"));
      return { order, left: assign.mock.calls.length > 0 };
    }

    it("a_window_that_refuses_keeps_sessions_and_text", async () => {
      expect(await everywhere([false])).toEqual({
        order: ["windows"],
        left: false,
      });
    });

    it.each([204, 503])(
      "nothing_stops_the_deletion_once_the_sessions_ended (logout answers %i)",
      async (logout) => {
        // A second question would be refused.
        expect(await everywhere([true, false], { logout })).toEqual({
          order: ["windows", "sessions", "/bff/logout", "forget"],
          left: true,
        });
      },
    );

    it("sessions_that_did_not_end_keep_the_text", async () => {
      const first = () => Promise.reject(new Error("offline"));
      expect(await everywhere([true], { first })).toEqual({
        order: ["windows", "sessions", "failed"],
        left: false,
      });
    });
  });

  it("switch_posts_household_then_reloads", async () => {
    const {
      account: acc,
      fetch,
      reload,
    } = account(() => json({ household_id: B }));
    await acc.switchTo(B);
    const [path, init] = fetch.mock.calls[0] ?? [];
    const headers = new Headers(init?.headers);
    expect([path, init?.method, init?.body]).toEqual([
      "/bff/household",
      "POST",
      JSON.stringify({ household_id: B }),
    ]);
    expect(headers.get("x-stube-csrf")).toBe("csrf");
    expect(headers.get("idempotency-key")).toBe("key-1");
    expect(headers.get("content-type")).toBe("application/json");
    expect(reload).toHaveBeenCalledOnce();
  });

  it("failed_switch_throws_the_problem_and_keeps_the_page", async () => {
    const { account: acc, reload } = account(() =>
      json(
        {
          type: "urn:stube:problem:not-found",
          title: "Not found",
          status: 404,
        },
        404,
      ),
    );
    await expect(acc.switchTo(B)).rejects.toMatchObject({
      title: "Not found",
    });
    expect(reload).not.toHaveBeenCalled();
  });

  it("sign_out_clears_session_layout", async () => {
    const storage = sessionStorage;
    storage.clear();
    storage.setItem("stube-window-layout:v1:account-a:home", "layout");
    const {
      account: acc,
      fetch,
      assign,
    } = account(() => new Response(null, { status: 204 }), undefined, storage);
    await acc.signOut();
    expect(fetch.mock.calls[0]?.[0]).toBe("/bff/logout");
    expect(fetch.mock.calls[0]?.[1]?.method).toBe("POST");
    expect(storage.length).toBe(0);
    expect(assign).toHaveBeenCalledWith("/");
  });

  it("keeps the page when a window refuses to close", async () => {
    const refused = account(
      () => json({}),
      () => Promise.resolve(false),
    );
    expect(await refused.account.restart()).toBe(false);
    expect(refused.reload).not.toHaveBeenCalled();

    const agreed = account(() => json({}));
    expect(await agreed.account.restart()).toBe(true);
    expect(agreed.reload).toHaveBeenCalledOnce();
  });
});
