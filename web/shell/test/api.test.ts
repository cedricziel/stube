import { describe, expect, it, vi } from "vitest";
import { createApi, type ApiEnv } from "../src/context/api.ts";
import {
  createReauth,
  type ReauthEnv,
  type ReauthPurpose,
} from "../src/context/reauth.ts";

type Handler = (request: Request) => Response | Promise<Response>;

function api(handler: Handler, overrides: Partial<ApiEnv> = {}) {
  const requests: Request[] = [];
  let key = 0;
  const env: ApiEnv = {
    origin: "https://stube.test",
    fetch: async (input, init) => {
      const request = new Request(new URL(input, "https://stube.test"), init);
      requests.push(request);
      return handler(request);
    },
    csrfToken: () => "csrf-1",
    newKey: () => `key-${String(++key)}`,
    reauth: () => Promise.resolve(false),
    moduleIds: () => ["files", "music"],
    ...overrides,
  };
  return { api: createApi(env), requests };
}

const problem = (status: number, type: string, headers = {}) =>
  new Response(JSON.stringify({ type, title: "Problem", status }), {
    status,
    headers: { "content-type": "application/problem+json", ...headers },
  });

describe("ctx.api.fetch", () => {
  it("same_key_on_retry", async () => {
    let attempt = 0;
    const { api: access, requests } = api(() => {
      if (++attempt < 3) throw new TypeError("network down");
      return new Response(null, { status: 201 });
    });
    const response = await access.fetch("/api/v1/files/uploads", {
      method: "POST",
      body: "{}",
    });
    expect(response.status).toBe(201);
    expect(requests).toHaveLength(3);
    const keys = requests.map((r) => r.headers.get("idempotency-key"));
    expect(keys).toEqual(["key-1", "key-1", "key-1"]);
  });

  it("gives_up_after_two_retries", async () => {
    const { api: access, requests } = api(() => {
      throw new TypeError("network down");
    });
    await expect(
      access.fetch("/api/v1/files/uploads", { method: "POST" }),
    ).rejects.toThrow(TypeError);
    expect(requests).toHaveLength(3);
  });

  it("does_not_retry_safe_or_aborted_requests", async () => {
    const { api: access, requests } = api(() => {
      throw new TypeError("network down");
    });
    await expect(access.fetch("/api/v1/files")).rejects.toThrow(TypeError);
    expect(requests).toHaveLength(1);

    const abort = new AbortController();
    abort.abort();
    const aborted = api(() => {
      throw new DOMException("aborted", "AbortError");
    });
    await expect(
      aborted.api.fetch("/api/v1/files", {
        method: "POST",
        signal: abort.signal,
      }),
    ).rejects.toThrow("aborted");
    expect(aborted.requests).toHaveLength(1);
  });

  it("does_not_retry_a_stream_body", async () => {
    const { api: access, requests } = api(() => {
      throw new TypeError("network down");
    });
    await expect(
      access.fetch("/api/v1/files/uploads", {
        method: "PUT",
        body: new ReadableStream(),
        duplex: "half",
      } as RequestInit),
    ).rejects.toThrow(TypeError);
    expect(requests).toHaveLength(1);
  });

  it("csrf_header_only_on_unsafe_methods", async () => {
    const { api: access, requests } = api(() => new Response(null));
    for (const method of ["GET", "HEAD", "OPTIONS", "POST", "put", "DELETE"])
      await access.fetch("/api/v1/files", { method });
    const seen = requests.map((r) => [
      r.method,
      r.headers.get("x-stube-csrf"),
      r.headers.get("idempotency-key") !== null,
    ]);
    expect(seen).toEqual([
      ["GET", null, false],
      ["HEAD", null, false],
      ["OPTIONS", null, false],
      ["POST", "csrf-1", true],
      ["PUT", "csrf-1", true],
      ["DELETE", "csrf-1", true],
    ]);
    expect(requests.every((r) => r.credentials === "same-origin")).toBe(true);
  });

  it("keeps_a_caller_supplied_idempotency_key", async () => {
    const { api: access, requests } = api(() => new Response(null));
    await access.fetch("/api/v1/household/invitations", {
      method: "POST",
      headers: { "Idempotency-Key": "mine" },
    });
    expect(requests[0]?.headers.get("idempotency-key")).toBe("mine");
  });

  it("refuses_other_origins", async () => {
    const { api: access, requests } = api(() => new Response(null));
    for (const path of [
      "https://evil.example/api",
      "//evil.example/api",
      "api/v1/files",
      "/\\evil.example",
    ])
      await expect(access.fetch(path)).rejects.toThrow(TypeError);
    expect(requests).toHaveLength(0);
  });

  it("step_up_problem_opens_dialog_then_retries_once", async () => {
    let attempt = 0;
    const reauth = vi.fn<(purpose: ReauthPurpose) => Promise<boolean>>(() =>
      Promise.resolve(true),
    );
    const { api: access, requests } = api(
      () =>
        ++attempt === 1
          ? problem(401, "urn:stube:problem:step-up-required")
          : new Response(null, { status: 201 }),
      { reauth },
    );
    const response = await access.fetch("/api/v1/me/app-passwords", {
      method: "POST",
      body: '{"name":"Phone"}',
    });
    expect(reauth).toHaveBeenCalledExactlyOnceWith("step_up");
    expect(response.status).toBe(201);
    expect(requests).toHaveLength(2);
    expect(await requests[1]?.text()).toBe('{"name":"Phone"}');
    // The refused attempt's 401 is stored under the first key, so the retry needs its own.
    expect(requests[1]?.headers.get("idempotency-key")).toBe("key-2");
  });

  it("a_lost_reply_after_step_up_repeats_the_key_that_was_used", async () => {
    let attempt = 0;
    const reauth = vi.fn(() => Promise.resolve(true));
    const { api: access, requests } = api(
      () => {
        attempt++;
        if (attempt === 1)
          return problem(401, "urn:stube:problem:step-up-required");
        if (attempt < 5) throw new TypeError("reply lost");
        return new Response(null, { status: 201 });
      },
      { reauth },
    );
    const create = () =>
      access.fetch("/api/v1/me/app-passwords", {
        method: "POST",
        headers: { "Idempotency-Key": '"mine"' },
      });
    await expect(create()).rejects.toThrow("reply lost");
    // The caller knows only its own key; the server may have answered under the new one.
    expect((await create()).status).toBe(201);
    expect(requests.map((r) => r.headers.get("idempotency-key"))).toEqual([
      '"mine"',
      "key-1",
      "key-1",
      "key-1",
      "key-1",
    ]);
    expect(reauth).toHaveBeenCalledTimes(1);
  });

  it("a_stored_refusal_is_never_replayed_after_reauth", async () => {
    let attempt = 0;
    const { api: access, requests } = api(
      () =>
        ++attempt < 4
          ? problem(401, "urn:stube:problem:step-up-required")
          : new Response(null, { status: 201 }),
      { reauth: () => Promise.resolve(true) },
    );
    const create = () =>
      access.fetch("/api/v1/me/app-passwords", {
        method: "POST",
        headers: { "Idempotency-Key": '"mine"' },
      });
    expect((await create()).status).toBe(401);
    expect((await create()).status).toBe(201);
    expect(requests.map((r) => r.headers.get("idempotency-key"))).toEqual([
      '"mine"',
      "key-1",
      "key-1",
      "key-2",
    ]);
  });

  it("retries_after_reauth_only_once", async () => {
    const reauth = vi.fn(() => Promise.resolve(true));
    const { api: access, requests } = api(
      () => problem(401, "urn:stube:problem:step-up-required"),
      { reauth },
    );
    const response = await access.fetch("/api/v1/me/app-passwords", {
      method: "POST",
    });
    expect(response.status).toBe(401);
    expect(reauth).toHaveBeenCalledTimes(1);
    expect(requests).toHaveLength(2);
  });

  it("declined_reauth_returns_the_problem", async () => {
    const { api: access, requests } = api(
      () => problem(401, "urn:stube:problem:step-up-required"),
      { reauth: () => Promise.resolve(false) },
    );
    const response = await access.fetch("/api/v1/me/app-passwords", {
      method: "POST",
    });
    expect(response.status).toBe(401);
    expect(requests).toHaveLength(1);
  });

  it("admin_path_without_admin_sign_in_asks_for_admin", async () => {
    const reauth = vi.fn(() => Promise.resolve(false));
    const { api: access } = api(
      () => problem(401, "urn:stube:problem:unauthenticated"),
      { reauth },
    );
    await access.fetch("/api/v1/admin/accounts");
    expect(reauth).toHaveBeenCalledExactlyOnceWith("admin");
    // Outside the admin prefix a 401 means signed out, not a missing admin sign-in.
    reauth.mockClear();
    await access.fetch("/api/v1/household");
    expect(reauth).not.toHaveBeenCalled();
  });

  it("stale_admin_sign_in_asks_for_admin", async () => {
    // `step_up` would renew the household sign-in, and the retry would fail again.
    const reauth = vi.fn(() => Promise.resolve(true));
    const { api: access, requests } = api(
      () =>
        requests.length === 1
          ? problem(401, "urn:stube:problem:step-up-required")
          : new Response(null, { status: 201 }),
      { reauth },
    );
    const response = await access.fetch(
      "/api/v1/admin/accounts/a/recovery-link",
      { method: "POST" },
    );
    expect(response.status).toBe(201);
    expect(reauth).toHaveBeenCalledExactlyOnceWith("admin");
  });

  it("admin_path_with_the_household_token_asks_for_admin", async () => {
    // Without an admin sign-in the server uses the household token there.
    const reauth = vi.fn(() => Promise.resolve(false));
    const { api: access } = api(
      () =>
        problem(403, "urn:stube:problem:forbidden", {
          "www-authenticate":
            'Bearer error="insufficient_scope", scope="instance:admin"',
        }),
      { reauth },
    );
    await access.fetch("/api/v1/admin/accounts");
    expect(reauth).toHaveBeenCalledExactlyOnceWith("admin");
  });

  it("insufficient_scope_of_a_listed_module_asks_for_scope", async () => {
    const reauth = vi.fn(() => Promise.resolve(false));
    const challenge = (scope: string) => () =>
      problem(403, "urn:stube:problem:forbidden", {
        "www-authenticate": `Bearer error="insufficient_scope", scope="${scope}"`,
      });
    await api(challenge("music:write"), { reauth }).api.fetch("/api/v1/music");
    expect(reauth).toHaveBeenCalledExactlyOnceWith("scope", "music");
    reauth.mockClear();
    await api(challenge("photos:read"), { reauth }).api.fetch("/api/v1/photos");
    await api(challenge("core:admin"), { reauth }).api.fetch("/api/v1/x");
    expect(reauth).not.toHaveBeenCalled();
  });
});

describe("ctx.api.mediaUrl", () => {
  it("returns_only_same_origin_urls", () => {
    const { api: access } = api(() => new Response(null));

    expect(access.mediaUrl("/api/files/v1/files/42/content")).toBe(
      "https://stube.test/api/files/v1/files/42/content",
    );
    for (const path of [
      "https://evil.example/api",
      "//evil.example/api",
      "api/files/v1/files/42/content",
      "/\\evil.example",
      "/\t/evil.example/media",
    ])
      expect(() => access.mediaUrl(path)).toThrow(TypeError);
  });
});

class FakeChannel {
  static readonly all: FakeChannel[] = [];
  readonly listeners: ((event: MessageEvent) => void)[] = [];
  closed = false;
  readonly name: string;
  constructor(name: string) {
    this.name = name;
    FakeChannel.all.push(this);
  }
  addEventListener(_: "message", cb: (event: MessageEvent) => void) {
    this.listeners.push(cb);
  }
  close() {
    this.closed = true;
  }
  deliver(data: unknown) {
    for (const cb of this.listeners) cb({ data } as MessageEvent);
  }
}

function reauthEnv(overrides: Partial<ReauthEnv> = {}) {
  const order: string[] = [];
  const popup = { closed: false };
  const focus = new Set<() => void>();
  const openPopup = vi.fn((url: string) => {
    order.push(`popup ${url}`);
    return popup;
  });
  const hidden = vi.fn();
  const waiting = vi.fn<ReauthEnv["waiting"]>(() => hidden);
  const env: ReauthEnv = {
    waiting,
    confirm: () => Promise.resolve(true),
    openPopup,
    channel: (name) => new FakeChannel(name),
    saveDesktop: () => {
      order.push("save");
      return Promise.resolve();
    },
    assign: (url) => order.push(`assign ${url}`),
    deepLink: () => "/app/settings/security",
    onFocus: (cb) => {
      focus.add(cb);
      return () => focus.delete(cb);
    },
    graceMs: 5,
    ...overrides,
  };
  return { env, order, popup, openPopup, focus, waiting, hidden };
}

describe("re-authentication", () => {
  it("popup_success_on_channel_resolves_true", async () => {
    FakeChannel.all.length = 0;
    const { env, order } = reauthEnv();
    const done = createReauth(env)("step_up");
    await vi.waitFor(() => {
      expect(FakeChannel.all).toHaveLength(1);
    });
    const channel = FakeChannel.all[0];
    expect(channel?.name).toBe("stube-bff");
    channel?.deliver({ type: "stube-bff", purpose: "admin", ok: true });
    channel?.deliver({ type: "stube-bff", purpose: "step_up", ok: true });
    await expect(done).resolves.toBe(true);
    expect(order).toEqual(["popup /bff/login?mode=popup&purpose=step_up"]);
    expect(channel?.closed).toBe(true);
  });

  it("declined_dialog_opens_nothing", async () => {
    const { env, order } = reauthEnv({ confirm: () => Promise.resolve(false) });
    await expect(createReauth(env)("admin")).resolves.toBe(false);
    expect(order).toEqual([]);
  });

  it("closed_popup_asks_the_person_who_is_back_whether_to_cancel", async () => {
    const { env, popup, focus, waiting, hidden } = reauthEnv({ graceMs: 1 });
    const done = createReauth(env)("step_up");
    await vi.waitFor(() => {
      expect(focus.size).toBe(1);
    });
    for (const cb of focus) cb();
    popup.closed = true;
    for (const cb of focus) cb();
    for (const cb of focus) cb();
    await vi.waitFor(() => {
      expect(waiting).toHaveBeenCalledTimes(1);
    });
    expect(waiting.mock.calls[0]?.[0]).toBe("step_up");
    waiting.mock.calls[0]?.[2]();
    await expect(done).resolves.toBe(false);
    expect(hidden).toHaveBeenCalledTimes(1);
    expect(focus.size).toBe(0);
  });

  it("popup_cut_off_by_an_opener_policy_still_answers_after_a_look_back", async () => {
    FakeChannel.all.length = 0;
    const { env, popup, focus, waiting, hidden } = reauthEnv({ graceMs: 1 });
    popup.closed = true;
    const done = createReauth(env)("admin");
    await vi.waitFor(() => {
      expect(focus.size).toBe(1);
    });
    for (const cb of focus) cb();
    await vi.waitFor(() => {
      expect(waiting).toHaveBeenCalledTimes(1);
    });
    FakeChannel.all[0]?.deliver({
      type: "stube-bff",
      purpose: "admin",
      ok: true,
    });
    await expect(done).resolves.toBe(true);
    expect(hidden).toHaveBeenCalledTimes(1);
  });

  it("popup_cut_off_by_an_opener_policy_still_answers", async () => {
    FakeChannel.all.length = 0;
    const { env, popup, focus } = reauthEnv({ graceMs: 1 });
    // The browser reports it as closed although the person is signing in there.
    popup.closed = true;
    const settled = vi.fn();
    const done = createReauth(env)("admin").finally(settled);
    await vi.waitFor(() => {
      expect(FakeChannel.all).toHaveLength(1);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(settled).not.toHaveBeenCalled();
    FakeChannel.all[0]?.deliver({
      type: "stube-bff",
      purpose: "admin",
      ok: true,
    });
    await expect(done).resolves.toBe(true);
    expect(focus.size).toBe(0);
  });

  it("concurrent_requests_share_one_popup", async () => {
    FakeChannel.all.length = 0;
    const { env, openPopup } = reauthEnv();
    const reauth = createReauth(env);
    const both = Promise.all([reauth("step_up"), reauth("step_up")]);
    await vi.waitFor(() => {
      expect(FakeChannel.all).toHaveLength(1);
    });
    FakeChannel.all[0]?.deliver({
      type: "stube-bff",
      purpose: "step_up",
      ok: true,
    });
    await expect(both).resolves.toEqual([true, true]);
    expect(openPopup).toHaveBeenCalledTimes(1);
  });

  it("popup_blocked_falls_back_to_redirect_after_save", async () => {
    const { env, order } = reauthEnv({
      openPopup: (url) => {
        order.push(`popup ${url}`);
        return null;
      },
    });
    void createReauth(env)("scope");
    await vi.waitFor(() => {
      expect(order).toHaveLength(3);
    });
    expect(order).toEqual([
      "popup /bff/login?mode=popup&purpose=scope",
      "save",
      `assign /bff/login?mode=redirect&purpose=scope&return_to=${encodeURIComponent("/app/settings/security")}`,
    ]);
  });
});
