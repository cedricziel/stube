import { describe, expect, it, vi } from "vitest";
import { boot, BootError, type BootEnv } from "../src/boot/boot.ts";
import { manifestFixture, sessionFixture } from "./fixtures.ts";

function env(responses: Record<string, () => Response>, href: string) {
  const calls: string[] = [];
  const assign = vi.fn<(url: string) => void>();
  const e: BootEnv = {
    fetch: (input, init) => {
      const path = input;
      calls.push(path);
      expect(init?.credentials).toBe("same-origin");
      const respond = responses[path];
      return Promise.resolve(
        respond ? respond() : new Response(null, { status: 404 }),
      );
    },
    location: { href, assign },
  };
  return { env: e, calls, assign };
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
