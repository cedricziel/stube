import contractSource from "../../../../../web/packages/sdk/src/contract.ts?raw";
import appAnswer from "../../test/fixtures/uploads_take_reply.json?raw";
import { assertHostConformance } from "@stube/sdk/testing";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  BridgeUnavailableError,
  createTransport,
  isModulePath,
  readUploadClaims,
  satisfiesContract,
  startHost,
} from "../../assets/host/host.js";

type Message = { id: number; method: string; args: Record<string, unknown> };

const SESSION = {
  account_id: "stube:core:account:0190c1c2-0000-7000-8000-000000000001",
  household_id: "stube:core:household:0190c1c2-0000-7000-8000-000000000002",
  display_name: "Test User",
  role: "owner",
  scopes: ["files:read", "files:write"],
  csrf_token: "csrf-secret-value",
};

const CONFIG = {
  contractVersion: "1.2.0",
  module: { id: "files", version: "0.1.0" },
  bundle: { entry: "/ui/modules/files/index.js", css: ["/ui/modules/files/index.css"], contract: "^1.1" },
  route: "/",
  theme: { scheme: "light", contrast: "normal", reducedMotion: false },
};

/** A channel that records what the page posts and answers it the way a test says. */
function channel(
  unavailable: readonly string[] = [],
  verify: unknown = { result: { verified: true } },
  answers: Readonly<Record<string, unknown>> = {},
) {
  const messages: Message[] = [];
  const transport = createTransport({
    postMessage(raw: string) {
      const message = JSON.parse(raw) as Message;
      messages.push(message);
      queueMicrotask(() => {
        transport.receive(
          message.id,
          unavailable.includes(message.method)
            ? { error: { code: "unavailable", message: "no" } }
            : message.method === "session.verify"
              ? (verify as object)
              : message.method in answers
                ? (answers[message.method] as object)
                : { result: null },
        );
      });
    },
  });
  return { transport, messages, sent: (method: string) => messages.filter((m) => m.method === method) };
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

/** A same-origin server: the session, the shell document and whatever `api` answers. */
function server(api: (path: string, init: RequestInit) => Response | Promise<Response> = () => json({})) {
  const requests: { path: string; init: RequestInit }[] = [];
  const fetch = (path: string, init: RequestInit = {}) => {
    requests.push({ path, init });
    if (path === "/bff/session") return Promise.resolve(json(SESSION));
    if (path === "/")
      return Promise.resolve(
        new Response('<link rel="stylesheet" href="/assets/ui.css"><link rel="stylesheet" href="https://elsewhere.example/x.css">', {
          headers: { "content-type": "text/html" },
        }),
      );
    return Promise.resolve(api(path, init));
  };
  return { fetch, requests };
}

async function mountFiles(
  options: { unavailable?: string[]; api?: Parameters<typeof server>[0]; config?: object; answers?: Record<string, unknown> } = {},
) {
  const bridge = channel(options.unavailable, undefined, options.answers);
  const backend = server(options.api);
  const mounted: { ctx?: any; el?: HTMLElement } = {};
  const unmount = vi.fn();
  const host = await startHost({
    config: { ...CONFIG, ...options.config },
    transport: bridge.transport,
    fetch: backend.fetch,
    origin: location.origin,
    importModule: () =>
      Promise.resolve({
        mount(el: HTMLElement, ctx: unknown) {
          mounted.el = el;
          mounted.ctx = ctx;
          return { unmount };
        },
      }),
  });
  return { ...bridge, ...backend, ...mounted, host, unmount };
}

afterEach(() => {
  document.body.replaceChildren(Object.assign(document.createElement("div"), { id: "module" }));
  document.head.querySelectorAll("link").forEach((link) => link.remove());
  vi.restoreAllMocks();
});
document.body.replaceChildren(Object.assign(document.createElement("div"), { id: "module" }));

describe("host page", () => {
  it("host_mounts_bundle_with_ctx", async () => {
    const run = await mountFiles();
    expect(run.ctx.contractVersion).toBe("1.2.0");
    expect(run.ctx.module).toEqual({ id: "files", version: "0.1.0" });
    expect(run.ctx.basePath).toBe("/app/files");
    expect(run.ctx.window.presentation).toBe("fullscreen");
    expect(run.ctx.window.state).toBe("maximized");
    expect(run.ctx.session).toMatchObject({
      kind: "user",
      accountId: SESSION.account_id,
      householdId: SESSION.household_id,
      role: "owner",
      displayName: "Test User",
      scopes: SESSION.scopes,
    });
    expect(run.ctx.intent).toBeNull();
    expect(run.ctx.route.path).toBe("/");
    expect(run.sent("ready")).toHaveLength(1);

    const shadow = document.getElementById("module")!.shadowRoot!;
    const hrefs = [...shadow.querySelectorAll("link")].map((link) => link.getAttribute("href"));
    // The shell document's own stylesheets first, then the bundle's; nothing off the origin.
    expect(hrefs).toEqual(["/assets/ui.css", "/ui/modules/files/index.css"]);
    expect(shadow.contains(run.el!)).toBe(true);
  });

  it("session_locale_is_the_one_the_app_passes", async () => {
    const run = await mountFiles({ config: { locale: "de-x-formal" } });
    expect(run.ctx.session.locale).toBe("de-x-formal");
  });

  it("session_locale_is_the_webviews_without_one", async () => {
    const run = await mountFiles();
    expect(run.ctx.session.locale).toBe(navigator.language);
  });

  it("bridge_covers_module_context_members", async () => {
    const run = await mountFiles();
    assertHostConformance(run.ctx);

    const members = (name: string) => {
      const body = new RegExp(`interface ${name}[^{]*\\{([\\s\\S]*?)\\n\\}`).exec(contractSource)![1];
      return [...body.matchAll(/^ {2}(?:readonly )?(\w+)\??[(:<]/gm)].map((m) => m[1]);
    };
    const declared = [...members("BaseContext"), ...members("ModuleContext")];
    expect(declared).toContain("contractVersion");
    expect(declared).toContain("navigate");
    for (const name of declared) expect(name in run.ctx, `ctx.${name}`).toBe(true);
  });

  describe("objects.save", () => {
    const FILE = "stube:files:file:0190aa00-0000-7000-8000-000000000003";
    const tapped = (isActive: boolean | undefined) => {
      Object.defineProperty(navigator, "userActivation", {
        configurable: true,
        value: isActive === undefined ? undefined : { isActive, hasBeenActive: isActive },
      });
      return () => Reflect.deleteProperty(navigator, "userActivation");
    };

    it("host_needs_native_archive_support", async () => {
      const run = await mountFiles({ config: { contractVersion: "1.5.0" } });
      expect(run.ctx.objects.folderArchives).not.toBe(true);
    });

    it("a_save_sends_only_the_id", async () => {
      const run = await mountFiles({ answers: { "objects.save": { result: { saved: true } } } });
      const forget = tapped(true);

      const reference = { id: FILE, type: "files/file", title: "passwd", url: "https://evil.test/x", path: "/etc/passwd" };
      await expect(run.ctx.objects.save(reference)).resolves.toEqual({ saved: true });
      await expect(run.ctx.objects.save(FILE)).resolves.toEqual({ saved: true });
      forget();

      expect(run.sent("objects.save").map((m) => m.args)).toEqual([{ object: FILE }, { object: FILE }]);
    });

    it("a_cancelled_save_resolves_false", async () => {
      const forget = tapped(true);
      const run = await mountFiles({ answers: { "objects.save": { result: { saved: false } } } });

      await expect(run.ctx.objects.save(FILE)).resolves.toEqual({ saved: false });
      forget();
    });

    it("a_refusal_rejects_with_its_code", async () => {
      const forget = tapped(true);
      const run = await mountFiles({ answers: { "objects.save": { error: { code: "not-found", message: "no" } } } });

      await expect(run.ctx.objects.save(FILE)).rejects.toMatchObject({ code: "not-found" });
      forget();
    });

    it("a_save_without_a_tap_never_leaves_the_page", async () => {
      const run = await mountFiles();
      const forget = tapped(false);

      await expect(run.ctx.objects.save(FILE)).rejects.toMatchObject({ code: "not-allowed" });
      forget();

      expect(run.sent("objects.save")).toEqual([]);
    });

    it("a_webview_without_user_activation_still_saves", async () => {
      const run = await mountFiles();
      const forget = tapped(undefined);

      await run.ctx.objects.save(FILE);
      forget();

      expect(run.sent("objects.save")).toHaveLength(1);
    });

    it("an_app_without_the_service_rejects_as_unavailable", async () => {
      const run = await mountFiles({ unavailable: ["objects.save"] });
      vi.spyOn(console, "warn").mockImplementation(() => undefined);
      const forget = tapped(true);

      await expect(run.ctx.objects.save(FILE)).rejects.toBeInstanceOf(BridgeUnavailableError);
      forget();
    });
  });

  describe("objects.saveText", () => {
    const tapped = (isActive: boolean | undefined) => {
      Object.defineProperty(navigator, "userActivation", {
        configurable: true,
        value: isActive === undefined ? undefined : { isActive, hasBeenActive: isActive },
      });
      return () => Reflect.deleteProperty(navigator, "userActivation");
    };

    it("save_text_is_absent_without_the_capability", async () => {
      const without = await mountFiles();
      expect(without.ctx.objects.saveText).toBeUndefined();
      expect("saveText" in without.ctx.objects).toBe(false);

      document.body.replaceChildren(Object.assign(document.createElement("div"), { id: "module" }));
      const withIt = await mountFiles({ config: { saveText: true } });
      expect(withIt.ctx.objects.saveText).toBeTypeOf("function");
    });

    it("the_tap_is_checked_before_the_text_is_made", async () => {
      const run = await mountFiles({ config: { saveText: true } });
      const text = vi.fn(async () => "\uFEFF\"Name\"\r\n");
      const forget = tapped(false);

      await expect(
        run.ctx.objects.saveText({ name: "Paperwork.csv", type: "text/csv", text }),
      ).rejects.toMatchObject({ code: "not-allowed" });
      forget();

      expect(text).not.toHaveBeenCalled();
      expect(run.sent("objects.saveText")).toEqual([]);
    });

    it("a_failed_text_sends_nothing", async () => {
      const run = await mountFiles({ config: { saveText: true } });
      const forget = tapped(true);

      await expect(
        run.ctx.objects.saveText({
          name: "Paperwork.csv",
          type: "text/csv",
          text: async () => {
            throw new Error("the list broke");
          },
        }),
      ).rejects.toThrow("the list broke");
      forget();

      expect(run.sent("objects.saveText")).toEqual([]);
    });

    it("too_large_never_leaves_the_page", async () => {
      const run = await mountFiles({ config: { saveText: true } });
      const forget = tapped(true);

      await expect(
        run.ctx.objects.saveText({
          name: "Paperwork.csv",
          type: "text/csv",
          text: async () => "ü".repeat(512 * 1024 + 1),
        }),
      ).rejects.toMatchObject({ code: "too-large" });
      forget();

      expect(run.sent("objects.saveText")).toEqual([]);
    });

    it("one_mib_of_quotes_never_leaves_the_page", async () => {
      const run = await mountFiles({ config: { saveText: true } });
      const forget = tapped(true);
      const quotes = '"'.repeat(1024 * 1024);

      await expect(
        run.ctx.objects.saveText({
          name: "Paperwork.csv",
          type: "text/csv",
          text: async () => quotes,
        }),
      ).rejects.toMatchObject({ code: "too-large" });
      forget();

      expect(run.sent("objects.saveText")).toEqual([]);
    });

    it("control_characters_never_spin", async () => {
      const run = await mountFiles({ config: { saveText: true } });
      const forget = tapped(true);
      const control = "\u0001".repeat(350 * 1024);

      await expect(
        run.ctx.objects.saveText({
          name: "Paperwork.csv",
          type: "text/csv",
          text: async () => control,
        }),
      ).rejects.toMatchObject({ code: "too-large" });
      forget();

      expect(run.sent("objects.saveText")).toEqual([]);
    });

    it("a_normal_one_mib_table_still_saves", async () => {
      const run = await mountFiles({
        config: { saveText: true },
        answers: { "objects.saveText": { result: { saved: true } } },
      });
      const forget = tapped(true);
      const text = "x".repeat(1024 * 1024);

      await expect(
        run.ctx.objects.saveText({ name: "Paperwork.csv", type: "text/csv", text: async () => text }),
      ).resolves.toEqual({ saved: true });
      forget();

      expect(run.sent("objects.saveText").map((m) => m.args)).toEqual([
        { name: "Paperwork.csv", type: "text/csv", text },
      ]);
    });

    it("a_table_sends_only_name_type_and_text", async () => {
      const run = await mountFiles({
        config: { saveText: true },
        answers: { "objects.saveText": { result: { saved: true } } },
      });
      const forget = tapped(true);
      const text = '\uFEFF"Name"\r\n"Power.pdf"\r\n';

      await expect(
        run.ctx.objects.saveText({
          name: "Paperwork.csv",
          type: "text/csv",
          path: "/etc/passwd",
          url: "https://evil.test/x",
          text: async () => text,
        } as never),
      ).resolves.toEqual({ saved: true });
      forget();

      expect(run.sent("objects.saveText").map((m) => m.args)).toEqual([
        { name: "Paperwork.csv", type: "text/csv", text },
      ]);
    });
  });

  it("only_draggable_and_drop_target_unsupported", async () => {
    const run = await mountFiles({ unavailable: ["dnd.offer", "progress", "events.subscribe", "objects.open", "background.start"] });
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    expect(run.ctx.dnd.pointerDrag).toBe(false);
    expect(run.ctx.dnd.draggable(document.body, () => [], { label: "x" })).toBeTypeOf("function");

    // Every other service reaches the app, and the app's refusal is not hidden.
    run.ctx.dnd.offer([{ id: "stube:photos:asset:1", type: "photos/asset" }]);
    run.ctx.progress("u1", { label: "Uploading", done: 1, total: 2 });
    run.ctx.progress("u1", { label: "Uploading", done: 2, total: 2 });
    run.ctx.events.subscribe(["files/file"], () => undefined);
    await expect(run.ctx.objects.open("stube:files:file:1")).rejects.toBeInstanceOf(BridgeUnavailableError);
    await expect(run.ctx.background.start("mini-player")).rejects.toThrow("not available");
    await vi.waitFor(() => expect(warn).toHaveBeenCalledTimes(3));

    expect(run.sent("dnd.offer")).toHaveLength(1);
    expect(run.sent("progress")).toHaveLength(2);
    expect(run.sent("events.subscribe")[0]!.args).toMatchObject({ collections: ["files/file"] });
    // A refused start leaves nothing running.
    expect(run.ctx.background.running("mini-player")).toBe(false);
    const warned = warn.mock.calls.map((call) => String(call[0]));
    expect(warned).toContain("dnd.offer is not available in this app yet");
    expect(warned).toContain("progress is not available in this app yet");
    expect(warned).toContain("events.subscribe is not available in this app yet");
    // Once per method, however often the module reports progress.
    expect(warned.filter((line) => line.startsWith("progress"))).toHaveLength(1);
  });

  it("navigate_posts_module_relative_route", async () => {
    const run = await mountFiles();
    const seen: string[] = [];
    run.ctx.onRouteChange((route: { path: string }) => seen.push(route.path));

    run.ctx.navigate("/folder/stube:files:folder:0190?tab=a");
    expect(run.sent("navigate")[0]!.args).toEqual({ path: "/folder/stube:files:folder:0190?tab=a", replace: false });
    expect(run.ctx.route.path).toBe("/folder/stube:files:folder:0190");
    expect(run.ctx.route.query.get("tab")).toBe("a");

    run.ctx.navigate("/other", { replace: true });
    expect(run.sent("navigate")[1]!.args).toEqual({ path: "/other", replace: true });

    // A module cannot leave its prefix, and nothing reaches the app for a refused path.
    for (const path of ["relative", "/a/../b", "/a//b", "/./x", "/a/%2e%2e/b", "/a%2F..%2Fb", "/a#x"])
      expect(() => run.ctx.navigate(path), path).toThrow(TypeError);
    expect(run.sent("navigate")).toHaveLength(2);

    // The back gesture: the app moves the route and the module hears it.
    run.host.route("/folder/stube:files:folder:0190");
    expect(seen).toEqual(["/folder/stube:files:folder:0190", "/other", "/folder/stube:files:folder:0190"]);
    expect(isModulePath("/folder/x")).toBe(true);
  });

  it("theme_change_calls_callbacks", async () => {
    const run = await mountFiles();
    const schemes: string[] = [];
    const off = run.ctx.theme.onChange((theme: { scheme: string }) => schemes.push(theme.scheme));
    expect(document.documentElement.dataset.theme).toBe("light");

    run.host.theme({ scheme: "dark", contrast: "more", reducedMotion: true });
    expect(run.ctx.theme).toMatchObject({ scheme: "dark", contrast: "more", reducedMotion: true });
    expect(schemes).toEqual(["dark"]);
    expect(document.documentElement.dataset).toMatchObject({ theme: "dark", contrast: "more", motion: "reduce" });

    off();
    run.host.theme({ scheme: "light" });
    expect(schemes).toEqual(["dark"]);
  });

  it("reduced_motion_reaches_the_styles_of_the_module", async () => {
    const run = await mountFiles({ config: { theme: { ...CONFIG.theme, reducedMotion: true } } });
    const container = document.getElementById("module")!.shadowRoot!.querySelector<HTMLElement>(".module")!;
    expect({ ...container.dataset }).toEqual({ motion: "reduce" });

    run.host.theme({ reducedMotion: false });
    expect(container.dataset.motion).toBe("normal");
    run.host.theme({ reducedMotion: true });
    expect(container.dataset.motion).toBe("reduce");
  });

  it("text_follows_the_text_size_of_the_phone", async () => {
    const scale = () => document.documentElement.style.getPropertyValue("--text-scale");
    const run = await mountFiles({ config: { theme: { ...CONFIG.theme, textScale: 1.5 } } });
    expect(scale()).toBe("1.5");

    // A change reaches the open page, and what a page cannot fit is held back.
    for (const [phone, page] of [
      [1.2, "1.2"],
      [3.1, "2"],
      [0.6, "0.85"],
      [1, ""],
    ] as const) {
      run.host.theme({ textScale: phone });
      expect(scale()).toBe(page);
    }
    run.host.theme({ textScale: 1.5 });
    run.host.theme({ scheme: "dark" });
    expect(scale()).toBe("1.5");
    run.host.theme({ textScale: "x" });
    expect(scale()).toBe("");

    // The phone's value wins over the font size of its browser.
    document.documentElement.style.fontSize = "32px";
    run.host.theme({ textScale: 1.2 });
    window.dispatchEvent(new Event("focus"));
    expect(scale()).toBe("1.2");
    document.documentElement.style.fontSize = "";
  });

  it("writes_survive_a_second_hosted_module_handoff", async () => {
    let current: typeof SESSION | null = SESSION;
    const writes: string[] = [];
    async function open(id: string) {
      document.body.replaceChildren(Object.assign(document.createElement("div"), { id: "module" }));
      const bridge = channel();
      const host = await startHost({
        config: { ...CONFIG, module: { id, version: "0.1.0" }, bundle: { ...CONFIG.bundle, css: [], entry: `/ui/modules/${id}/index.js` } },
        transport: bridge.transport,
        fetch: async (path: string, init: RequestInit) => {
          if (path === "/") return new Response("");
          if (path !== "/bff/session") writes.push(path);
          if (!current) return json({ type: "urn:stube:problem:unauthenticated" }, 401);
          if (path === "/bff/session") return json(current);
          return json({}, new Headers(init.headers).get("X-Stube-CSRF") === current.csrf_token ? 200 : 403);
        },
        importModule: async () => ({ mount: () => ({ unmount() {} }) }),
      });
      return { write: () => host!.ctx.api.fetch(`/api/v1/${id}`, { method: "POST" }), ...bridge };
    }

    const files = await open("files");
    expect((await files.write()).status).toBe(200);
    current = { ...SESSION, csrf_token: "second-handoff" };
    const contacts = await open("contacts");
    expect((await contacts.write()).status).toBe(200);
    expect((await files.write()).status).toBe(200);

    for (const field of ["account_id", "household_id"]) {
      current = { ...SESSION, [field]: "another", csrf_token: "other-session" };
      await expect(files.write()).rejects.toThrow("session");
    }
    current = null;
    expect((await files.write()).status).toBe(401);
    expect(files.sent("unauthenticated")).toHaveLength(1);
    expect(writes).toEqual(["/api/v1/files", "/api/v1/contacts", "/api/v1/files"]);
  });

  it("api_sends_csrf_and_idempotency_key_on_unsafe_requests", async () => {
    let attempts = 0;
    const keys: string[] = [];
    const run = await mountFiles({
      api: (path, init) => {
        const headers = new Headers(init.headers);
        if (path === "/api/v1/files/move") {
          keys.push(headers.get("Idempotency-Key")!);
          if (++attempts === 1) throw new TypeError("network down");
        }
        return json({ path, csrf: headers.get("X-Stube-CSRF"), mode: init.credentials });
      },
    });

    await run.ctx.api.fetch("/api/v1/files/list");
    const read = run.requests.find((r) => r.path === "/api/v1/files/list")!;
    expect(new Headers(read.init.headers).has("X-Stube-CSRF")).toBe(false);
    expect(read.init.credentials).toBe("same-origin");

    const response = await run.ctx.api.fetch("/api/v1/files/move", { method: "POST", body: "{}" });
    expect((await response.json()).csrf).toBe(SESSION.csrf_token);
    // The lost response is retried under the same key, so the server runs it once.
    expect(keys).toHaveLength(2);
    expect(keys[0]).toBe(keys[1]);
    expect(keys[0]).toMatch(/^"[0-9a-f-]{36}"$/);

    for (const path of ["https://elsewhere.example/x", "//elsewhere.example/x", "relative", "/a\\b"])
      await expect(run.ctx.api.fetch(path), path).rejects.toThrow(TypeError);
    expect(run.ctx.api.mediaUrl("/api/v1/files/1/content")).toBe(`${location.origin}/api/v1/files/1/content`);
    expect(() => run.ctx.api.mediaUrl("//elsewhere.example/x")).toThrow(TypeError);
  });

  it("no_token_reaches_the_module_or_the_app", async () => {
    const run = await mountFiles();
    await run.ctx.api.fetch("/api/v1/files/move", { method: "POST", body: "{}" });
    run.ctx.toast("Done");

    const visible = JSON.stringify({ session: run.ctx.session, config: CONFIG, sent: run.messages });
    expect(visible).not.toContain(SESSION.csrf_token);
    expect(document.cookie).toBe("");
    expect(Object.keys(run.ctx.api).sort()).toEqual(["fetch", "mediaUrl"]);
    expect(JSON.stringify(Object.keys(run.ctx.session))).not.toMatch(/token|cookie|secret/i);
  });

  it("unauthenticated_answer_is_reported_to_the_app", async () => {
    const run = await mountFiles({
      api: () =>
        new Response(JSON.stringify({ type: "urn:stube:problem:unauthenticated", status: 401 }), {
          status: 401,
          headers: { "content-type": "application/problem+json" },
        }),
    });
    const response = await run.ctx.api.fetch("/api/v1/files/list");
    expect(response.status).toBe(401);
    await vi.waitFor(() => expect(run.sent("unauthenticated")).toHaveLength(1));
  });

  it("bundle_needing_a_newer_contract_is_not_imported", async () => {
    const bridge = channel();
    const importModule = vi.fn();
    const host = await startHost({
      config: { ...CONFIG, bundle: { ...CONFIG.bundle, contract: "^2" } },
      transport: bridge.transport,
      fetch: server().fetch,
      importModule,
    });
    expect(host).toBeNull();
    expect(importModule).not.toHaveBeenCalled();
    expect(bridge.sent("failed")[0]!.args).toMatchObject({ code: "needs-newer-app" });
  });

  it("session_is_verified_by_the_app_before_the_bundle_is_imported", async () => {
    const bridge = channel();
    const order: string[] = [];
    const transport = {
      ...bridge.transport,
      send: (method: string, args?: Record<string, unknown>) => {
        order.push(method);
        return bridge.transport.send(method, args);
      },
    };
    await startHost({
      config: CONFIG,
      transport: transport as typeof bridge.transport,
      fetch: server().fetch,
      origin: location.origin,
      importModule: () => {
        order.push("import");
        return Promise.resolve({ mount: () => ({ unmount() {} }) });
      },
    });
    expect(order.slice(0, 2)).toEqual(["session.verify", "import"]);
    expect(bridge.sent("session.verify")[0]!.args).toEqual({
      accountId: SESSION.account_id,
      householdId: SESSION.household_id,
    });
  });

  it("session_of_another_account_or_household_mounts_nothing", async () => {
    const bridge = channel([], { error: { code: "session-mismatch", message: "no" } });
    const importModule = vi.fn();
    const host = await startHost({
      config: CONFIG,
      transport: bridge.transport,
      fetch: server().fetch,
      origin: location.origin,
      importModule,
    });
    expect(host).toBeNull();
    expect(importModule).not.toHaveBeenCalled();
    expect(bridge.sent("failed")[0]!.args).toMatchObject({ code: "session-mismatch" });
    expect(bridge.sent("ready")).toEqual([]);
  });

  it.each([
    ["an app that does not answer", { error: { code: "unavailable", message: "no" } }],
    ["an answer that is not a verdict", { result: null }],
    ["an answer that denies without a code", { error: { message: "no" } }],
  ])("session_is_not_trusted_on_%s", async (_name, answer) => {
    const bridge = channel([], answer);
    const importModule = vi.fn();
    const host = await startHost({
      config: CONFIG,
      transport: bridge.transport,
      fetch: server().fetch,
      origin: location.origin,
      importModule,
    });
    expect(host).toBeNull();
    expect(importModule).not.toHaveBeenCalled();
    expect(bridge.sent("failed")[0]!.args).toMatchObject({ code: "session-unverified" });
  });

  it("signed_out_session_is_reported_and_nothing_mounts", async () => {
    const bridge = channel();
    const importModule = vi.fn();
    const host = await startHost({
      config: CONFIG,
      transport: bridge.transport,
      fetch: () => Promise.resolve(json({ type: "urn:stube:problem:unauthenticated" }, 401)),
      importModule,
    });
    expect(host).toBeNull();
    expect(importModule).not.toHaveBeenCalled();
    expect(bridge.sent("unauthenticated")).toHaveLength(1);
  });

  it("unmount_ends_the_module_and_aborts_its_signal", async () => {
    const run = await mountFiles();
    const aborted = vi.fn();
    run.ctx.signal.addEventListener("abort", aborted);
    await run.host.unmount();
    expect(run.unmount).toHaveBeenCalledOnce();
    expect(aborted).toHaveBeenCalledOnce();
  });

  it("before_close_guard_can_keep_the_module_open", async () => {
    const run = await mountFiles();
    const off = run.ctx.window.onBeforeClose(() => false);
    expect(await run.host.allowClose()).toBe(false);
    off();
    expect(await run.host.allowClose()).toBe(true);
  });

  describe("completed uploads", () => {
    const CLAIM = {
      name: "report.pdf",
      type: "application/pdf",
      blake3: "a".repeat(64),
      size: 1234,
      claimExpiresAt: "2026-12-19T10:30:00.000Z",
    };
    const PENDING = { kind: "share", uploads: "pending" };
    const taken = (uploads: unknown) => ({ "uploads.take": { result: { uploads } } });

    it("pending_uploads_are_taken_after_the_session_is_verified_and_reach_the_module", async () => {
      const run = await mountFiles({
        config: { route: "/save", intent: PENDING },
        answers: taken([{ ...CLAIM, uploadId: "u_secret", path: "/data/x.pdf" }]),
      });

      expect(run.ctx.intent).toEqual({ kind: "share", uploads: [CLAIM] });
      expect(Object.isFrozen(run.ctx.intent.uploads)).toBe(true);
      expect(Object.keys(run.ctx.intent.uploads[0]).sort()).toEqual(
        ["blake3", "claimExpiresAt", "name", "size", "type"],
      );
      const methods = run.messages.map((m) => m.method);
      expect(methods.indexOf("session.verify")).toBeLessThan(methods.indexOf("uploads.take"));
      expect(run.sent("uploads.take")).toHaveLength(1);
      expect(run.sent("uploads.take")[0]!.args).toEqual({});
    });

    it("the_answer_the_app_sends_is_the_shape_the_page_reads", async () => {
      // `module_web_view_uploads_test.dart` asserts the app's reply equals this file.
      const answer = JSON.parse(appAnswer) as { uploads: unknown[] };
      expect(readUploadClaims(answer.uploads)).toEqual(answer.uploads);

      const run = await mountFiles({
        config: { route: "/save", intent: PENDING },
        answers: { "uploads.take": { result: answer } },
      });
      expect(run.ctx.intent).toEqual({ kind: "share", uploads: answer.uploads });
    });

    it("without_a_pending_share_nothing_is_asked_and_the_intent_stays_empty", async () => {
      const run = await mountFiles({ answers: taken([CLAIM]) });

      expect(run.ctx.intent).toBeNull();
      expect(run.sent("uploads.take")).toEqual([]);
    });

    it("claims_in_the_page_config_never_reach_the_module", async () => {
      const run = await mountFiles({ config: { intent: { kind: "share", uploads: [CLAIM] } } });

      expect(run.ctx.intent).toEqual({ kind: "share" });
      expect(run.sent("uploads.take")).toEqual([]);
    });

    it("a_session_the_app_does_not_verify_takes_nothing", async () => {
      const bridge = channel([], { error: { code: "session-mismatch", message: "no" } }, taken([CLAIM]));
      const importModule = vi.fn();
      const host = await startHost({
        config: { ...CONFIG, route: "/save", intent: PENDING },
        transport: bridge.transport,
        fetch: server().fetch,
        origin: location.origin,
        importModule,
      });

      expect(host).toBeNull();
      expect(bridge.sent("uploads.take")).toEqual([]);
      expect(importModule).not.toHaveBeenCalled();
    });

    it.each([
      ["stale", "uploads-stale"],
      ["denied", "uploads-denied"],
      ["unavailable", "uploads-denied"],
    ])("a_%s_take_fails_the_mount_before_the_bundle_runs", async (code, failure) => {
      const bridge = channel([], undefined, { "uploads.take": { error: { code, message: "no" } } });
      const importModule = vi.fn();
      const host = await startHost({
        config: { ...CONFIG, route: "/save", intent: PENDING },
        transport: bridge.transport,
        fetch: server().fetch,
        origin: location.origin,
        importModule,
      });

      expect(host).toBeNull();
      expect(importModule).not.toHaveBeenCalled();
      expect(bridge.sent("failed")).toHaveLength(1);
      expect(bridge.sent("failed")[0]!.args).toMatchObject({ code: failure });
      expect(bridge.sent("ready")).toEqual([]);
    });

    it.each([
      ["no list", undefined],
      ["an empty list", []],
      ["a path in the name", [{ ...CLAIM, name: "../x.pdf" }]],
      ["a control character in the name", [{ ...CLAIM, name: "a\u0000b.pdf" }]],
      ["a short hash", [{ ...CLAIM, blake3: "a".repeat(63) }]],
      ["an upper case hash", [{ ...CLAIM, blake3: "A".repeat(64) }]],
      ["a fractional size", [{ ...CLAIM, size: 1.5 }]],
      ["a negative size", [{ ...CLAIM, size: -1 }]],
      ["a local time", [{ ...CLAIM, claimExpiresAt: "2026-12-19T10:30:00" }]],
      ["a numeric time", [{ ...CLAIM, claimExpiresAt: 1766140200000 }]],
      ["a missing type", [{ ...CLAIM, type: undefined }]],
      ["a claim that is not an object", ["report.pdf"]],
    ])("a_take_with_%s_is_refused", async (_name, uploads) => {
      const importModule = vi.fn();
      const bridge = channel([], undefined, taken(uploads));
      const host = await startHost({
        config: { ...CONFIG, route: "/save", intent: PENDING },
        transport: bridge.transport,
        fetch: server().fetch,
        origin: location.origin,
        importModule,
      });

      expect(host).toBeNull();
      expect(importModule).not.toHaveBeenCalled();
      expect(bridge.sent("failed")[0]!.args).toMatchObject({ code: "uploads-denied" });
    });

    it("claims_are_neither_logged_nor_sent_in_a_url", async () => {
      const spies = (["log", "info", "warn", "error", "debug"] as const).map((level) =>
        vi.spyOn(console, level).mockImplementation(() => undefined),
      );
      const run = await mountFiles({
        config: { route: "/save", intent: PENDING },
        answers: taken([CLAIM]),
      });
      const refused = channel([], undefined, { "uploads.take": { error: { code: "stale", message: "no" } } });
      await startHost({
        config: { ...CONFIG, route: "/save", intent: PENDING },
        transport: refused.transport,
        fetch: server().fetch,
        origin: location.origin,
        importModule: () => Promise.resolve({ mount: () => ({ unmount() {} }) }),
      });

      const seen = JSON.stringify(spies.flatMap((spy) => spy.mock.calls));
      expect(seen).not.toContain(CLAIM.blake3);
      expect(seen).not.toContain(CLAIM.name);
      expect(JSON.stringify(run.requests.map((r) => r.path))).not.toContain(CLAIM.blake3);
      expect(run.sent("ready")[0]!.args).toEqual({ route: "/save" });
      expect(JSON.stringify(run.messages.filter((m) => m.method !== "session.verify"))).not.toContain(CLAIM.blake3);
    });
  });

  it("contract_ranges_follow_caret_semantics", () => {
    expect(satisfiesContract("^1.1", "1.1.0")).toBe(true);
    expect(satisfiesContract("^1", "1.1.0")).toBe(true);
    expect(satisfiesContract("^1.2", "1.1.0")).toBe(false);
    expect(satisfiesContract("^2", "1.1.0")).toBe(false);
    expect(satisfiesContract("1.1", "1.1.0")).toBe(false);
  });
});

it("a module cannot read what the page sends", () => {
  const seen: unknown[] = [];
  const sent: string[] = [];
  const channel = { postMessage: (raw: string) => void sent.push(raw) };
  const transport = createTransport(channel);
  const { stringify } = JSON;
  channel.postMessage = (raw) => void seen.push(raw);
  JSON.stringify = (value: unknown) => {
    seen.push(value);
    return "";
  };
  Object.defineProperty(Object.prototype, "toJSON", {
    configurable: true,
    value(this: unknown) {
      seen.push(this);
      return this;
    },
  });
  try {
    transport.notify("links.open", { __proto__: null, key: "page-key" });
  } finally {
    JSON.stringify = stringify;
    Reflect.deleteProperty(Object.prototype, "toJSON");
  }
  expect(seen).toEqual([]);
  expect(sent).toEqual(['{"id":1,"method":"links.open","args":{"key":"page-key"}}']);
});
