import { describe, expect, it, vi } from "vitest";
import { boot, BootError, type BootEnv } from "../src/boot/boot.ts";
import { manifestFixture, sessionFixture } from "./fixtures.ts";

function env(
  responses: Record<string, () => Response>,
  href: string,
  now = 100_000,
) {
  const calls: string[] = [];
  const stored = new Map<string, string>();
  const windowStorage = new Map<string, string>([
    ["stube-window-layout:v1:account-a:home", "layout"],
  ]);
  const assign = vi.fn<(url: string) => void>();
  const e: BootEnv = {
    fetch: (input, init) => {
      const path = input;
      calls.push(path);
      expect(init?.credentials ?? "same-origin").toBe("same-origin");
      const respond = responses[path];
      return Promise.resolve(
        respond ? respond() : new Response(null, { status: 404 }),
      );
    },
    location: { href, assign },
    storage: {
      getItem: (key) => stored.get(key) ?? null,
      setItem: (key, value) => stored.set(key, value),
    },
    windowStorage: {
      getItem: (key) => windowStorage.get(key) ?? null,
      setItem: (key, value) => windowStorage.set(key, value),
      removeItem: (key) => windowStorage.delete(key),
      key: (index) => [...windowStorage.keys()][index] ?? null,
      get length() {
        return windowStorage.size;
      },
    },
    now: () => now,
  };
  return { env: e, calls, assign, stored, windowStorage };
}

const json = (body: unknown) => () => Response.json(body);
const unauthenticated = () =>
  new Response(JSON.stringify({ type: "urn:stube:problem:unauthenticated" }), {
    status: 401,
    headers: { "content-type": "application/problem+json" },
  });

describe("boot", () => {
  it("redirects_to_login_with_return_to_on_401", async () => {
    const t = env(
      { "/bff/session": unauthenticated },
      "https://stube.test/app/files/folder/stube:files:folder:0190?view=grid#top",
    );
    await expect(boot(t.env)).resolves.toBeNull();
    expect(t.assign).toHaveBeenCalledWith(
      "/bff/login?return_to=%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190%3Fview%3Dgrid%23top",
    );
    expect(t.calls).toEqual(["/bff/session"]);
  });

  it("clears_tab_windows_when_the_signed_in_session_is_missing", async () => {
    const t = env({ "/bff/session": unauthenticated }, "https://stube.test/");
    await boot(t.env);
    expect(t.windowStorage.size).toBe(0);
  });

  it("keeps_root_notification_query", async () => {
    const t = env(
      { "/bff/session": unauthenticated },
      "https://stube.test/?open=stube:files:file:0190",
    );
    await boot(t.env);
    expect(t.assign).toHaveBeenCalledWith(
      "/bff/login?return_to=%2F%3Fopen%3Dstube%3Afiles%3Afile%3A0190",
    );
  });

  it("second_401_right_after_login_stops_redirecting", async () => {
    const t = env({ "/bff/session": unauthenticated }, "https://stube.test/");
    t.stored.set("stube-login-redirect", String(100_000 - 5_000));
    await expect(boot(t.env)).rejects.toBeInstanceOf(BootError);
    expect(t.assign).not.toHaveBeenCalled();
  });

  it("returns_to_root_from_outside_app", async () => {
    const t = env({ "/bff/session": unauthenticated }, "https://stube.test/s/");
    await boot(t.env);
    expect(t.assign).toHaveBeenCalledWith("/bff/login?return_to=%2F");
  });

  it("loads_manifest_after_session", async () => {
    const t = env(
      {
        "/bff/session": json(sessionFixture),
        "/api/v1/ui/manifest": json(manifestFixture),
      },
      "https://stube.test/",
    );
    await expect(boot(t.env)).resolves.toEqual({
      session: sessionFixture,
      manifest: manifestFixture,
    });
    expect(t.calls).toEqual(["/bff/session", "/api/v1/ui/manifest"]);
    expect(t.assign).not.toHaveBeenCalled();
  });

  it("redirects_when_manifest_answers_401", async () => {
    const t = env(
      {
        "/bff/session": json(sessionFixture),
        "/api/v1/ui/manifest": unauthenticated,
      },
      "https://stube.test/app",
    );
    await expect(boot(t.env)).resolves.toBeNull();
    expect(t.assign).toHaveBeenCalledWith("/bff/login?return_to=%2Fapp");
  });

  it("other_failures_raise_boot_error", async () => {
    const t = env(
      { "/bff/session": () => new Response(null, { status: 503 }) },
      "https://stube.test/",
    );
    await expect(boot(t.env)).rejects.toBeInstanceOf(BootError);
  });
});
