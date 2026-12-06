import { afterEach, describe, expect, it, vi } from "vitest";
import type { DesktopState } from "../src/desktop/persist.ts";
import { shellTheme } from "../src/context/services.ts";
import { createShell, type ShellEnv } from "../src/context/shell.ts";
import { SYSTEM_MODULES } from "../src/system.ts";
import type { SettingsContext } from "@stube/system/settings";
import { manifestFixture, sessionFixture } from "./fixtures.ts";

function media(matching: string[]) {
  return (query: string) => ({
    matches: matching.includes(query),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
}

function shellWith(fetch: ShellEnv["fetch"], { popup = true } = {}) {
  const channels: { name: string; listeners: ((e: MessageEvent) => void)[] }[] =
    [];
  const env: ShellEnv = {
    fetch,
    theme: shellTheme(media([])),
    openPopup: () => (popup ? { closed: false } : null),
    channel: (name) => {
      const channel = { name, listeners: [] as ((e: MessageEvent) => void)[] };
      channels.push(channel);
      return {
        addEventListener: (_: string, cb: (e: MessageEvent) => void) =>
          channel.listeners.push(cb),
        close: vi.fn(),
      } as unknown as BroadcastChannel;
    },
    assign: vi.fn(),
    reload: vi.fn(),
    newId: () => "w_1",
    newKey: () => "key",
    area: { width: 1280, height: 800 },
    locale: "de-DE",
    timeZone: "Europe/Berlin",
    document: new EventTarget() as unknown as ShellEnv["document"],
  };
  const shell = createShell(
    { session: sessionFixture, manifest: manifestFixture },
    env,
  );
  return { shell, channels, assign: env.assign, theme: env.theme.state };
}

function filesContext(shell: ReturnType<typeof shellWith>["shell"]) {
  const [files] = manifestFixture.modules;
  if (!files) throw new Error("fixture has no module");
  return shell.context(
    shell.windows.open(files) ?? "",
    new AbortController().signal,
  );
}

describe("shell services", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("windows_get_session_info_from_the_session", () => {
    const { shell } = shellWith(() => Promise.resolve(new Response()));
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const id = shell.windows.open(files) ?? "";
    const ctx = shell.context(id, new AbortController().signal);
    expect(ctx.session).toEqual({
      kind: "user",
      accountId: sessionFixture.account_id,
      householdId: sessionFixture.household_id,
      role: "owner",
      displayName: "Ada",
      locale: "de-DE",
      timeZone: "Europe/Berlin",
      scopes: sessionFixture.scopes,
    });
    expect(ctx.contractVersion).toBe("1.0.0");
    expect(ctx.module).toEqual({ id: "files", version: "0.1.0" });
  });

  it("step_up_asks_through_the_dialog_retries_and_rereads_the_session", async () => {
    let attempts = 0;
    const { shell, channels } = shellWith((path) => {
      if (path === "/bff/session")
        return Promise.resolve(
          Response.json({
            ...sessionFixture,
            scopes: [...sessionFixture.scopes, "music:read"],
          }),
        );
      return Promise.resolve(
        ++attempts === 1
          ? new Response(
              JSON.stringify({ type: "urn:stube:problem:step-up-required" }),
              {
                status: 401,
                headers: { "content-type": "application/problem+json" },
              },
            )
          : new Response(null, { status: 201 }),
      );
    });
    const ctx = filesContext(shell);
    const changed = vi.fn();
    shell.onReauthRequest(changed);
    const response = ctx.api.fetch("/api/v1/me/app-passwords", {
      method: "POST",
    });
    await vi.waitFor(() => {
      expect(shell.reauthRequest()?.purpose).toBe("step_up");
    });
    shell.reauthRequest()?.answer(true);
    expect(shell.reauthRequest()).toBeNull();
    await vi.waitFor(() => {
      expect(channels[0]?.listeners).toHaveLength(1);
    });
    channels[0]?.listeners[0]?.({
      data: { type: "stube-bff", purpose: "step_up", ok: true },
    } as MessageEvent);
    expect((await response).status).toBe(201);
    expect(changed).toHaveBeenCalledTimes(2);
    expect(ctx.session.scopes).toContain("music:read");
  });

  it("questions_for_different_purposes_wait_in_line", async () => {
    const { shell } = shellWith((path) =>
      Promise.resolve(
        new Response(
          JSON.stringify({
            type: path.startsWith("/api/v1/admin/")
              ? "urn:stube:problem:unauthenticated"
              : "urn:stube:problem:step-up-required",
          }),
          {
            status: 401,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      ),
    );
    const ctx = filesContext(shell);
    const stepUp = ctx.api.fetch("/api/v1/me/password", { method: "POST" });
    const admin = ctx.api.fetch("/api/v1/admin/accounts");
    await vi.waitFor(() => {
      expect(shell.reauthRequest()?.purpose).toBe("step_up");
    });
    shell.reauthRequest()?.answer(false);
    await vi.waitFor(() => {
      expect(shell.reauthRequest()?.purpose).toBe("admin");
    });
    shell.reauthRequest()?.answer(false);
    expect((await stepUp).status).toBe(401);
    expect((await admin).status).toBe(401);
  });

  it("theme_follows_media_queries", () => {
    const { state: theme } = shellTheme(
      media([
        "(prefers-color-scheme: dark)",
        "(prefers-reduced-motion: reduce)",
      ]),
    );
    expect([theme.scheme, theme.contrast, theme.reducedMotion]).toEqual([
      "dark",
      "normal",
      true,
    ]);
  });

  it("preferences_override_the_system", () => {
    const { state: theme, prefer } = shellTheme(
      media(["(prefers-color-scheme: dark)"]),
    );
    const changes = vi.fn();
    theme.onChange(changes);
    prefer({ theme: "light", contrast: "more", motion: "reduced" });
    expect([theme.scheme, theme.contrast, theme.reducedMotion]).toEqual([
      "light",
      "more",
      true,
    ]);
    expect(changes).toHaveBeenCalledWith(theme);
  });

  it("unsubscribing_one_theme_subscription_keeps_another_for_the_same_callback", () => {
    const { state, prefer } = shellTheme(media([]));
    const changes = vi.fn();
    const off = state.onChange(changes);
    state.onChange(changes);
    off();
    prefer({ theme: "dark", contrast: "system", motion: "system" });
    expect(changes).toHaveBeenCalledTimes(1);
  });

  it("modules_cannot_change_the_theme_preferences", () => {
    const { shell } = shellWith(() => Promise.resolve(new Response()));
    expect("prefer" in filesContext(shell).theme).toBe(false);
  });

  it("restores_the_stored_desktop_and_saves_changes", async () => {
    vi.useFakeTimers();
    const stored: DesktopState = {
      v: 1,
      windows: [
        {
          id: "w_a",
          app: "files",
          route: "/files/folder/x",
          x: 10,
          y: 10,
          w: 600,
          h: 400,
          state: "normal",
          snap: null,
        },
      ],
      order: ["w_a"],
      focused: "w_a",
      dock: { pinned: [], position: "right" },
      preferences: { theme: "system", contrast: "system", motion: "system" },
    };
    const fetch = vi.fn((_: string, init?: RequestInit) =>
      Promise.resolve(
        init?.method === "PUT"
          ? new Response(null, { status: 204 })
          : Response.json(stored),
      ),
    );
    const { shell } = shellWith(fetch);
    expect(await shell.loadDesktop()).toEqual(stored);
    expect(shell.windows.deepLink()).toBe("/app/files/folder/x");

    shell.windows.minimise("w_a");
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenLastCalledWith(
      "/api/v1/ui/desktop",
      expect.objectContaining({ method: "PUT" }),
    );
  });

  it("settings_appearance_applies_at_once_and_saves", async () => {
    vi.useFakeTimers();
    const fetch = vi.fn((_: string, init?: RequestInit) =>
      Promise.resolve(
        init?.method === "PUT"
          ? new Response(null, { status: 204 })
          : Response.json({
              v: 1,
              windows: [],
              order: [],
              focused: null,
              dock: { pinned: [], position: "bottom" },
              preferences: {
                theme: "odd",
                contrast: "system",
                motion: "system",
              },
            }),
      ),
    );
    const { shell, theme } = shellWith(fetch);
    await shell.loadDesktop();
    const settings = SYSTEM_MODULES.find((m) => m.id === "system:settings");
    if (!settings) throw new Error("no Settings app");
    const ctx = shell.context(
      shell.windows.open(settings) ?? "",
      new AbortController().signal,
    ) as SettingsContext;
    const appearance = ctx.appearance;
    if (!appearance) throw new Error("Settings got no appearance");
    expect(appearance.saved).toBe(true);
    expect(appearance.current()).toEqual({
      theme: "system",
      contrast: "system",
      motion: "system",
      dock: "bottom",
    });

    const docks: string[] = [];
    shell.appearance.onChange((a) => docks.push(a.dock));
    appearance.set({ theme: "dark", dock: "left" });
    expect(theme.scheme).toBe("dark");
    expect(docks).toEqual(["left"]);

    // A dock-only change leaves the theme alone.
    const themes = vi.fn();
    theme.onChange(themes);
    appearance.set({ dock: "right" });
    expect(themes).not.toHaveBeenCalled();
    expect(appearance.current()).toMatchObject({
      theme: "dark",
      dock: "right",
    });

    await vi.advanceTimersByTimeAsync(2000);
    const put = fetch.mock.calls.find(([, init]) => init?.method === "PUT");
    const body = JSON.parse(put?.[1]?.body as string) as DesktopState;
    expect(body.preferences.theme).toBe("dark");
    expect(body.dock.position).toBe("right");
  });

  it("only_settings_windows_get_appearance", () => {
    const { shell } = shellWith(() => Promise.resolve(new Response()));
    expect("appearance" in filesContext(shell)).toBe(false);
  });

  it("never_saves_a_desktop_it_could_not_read", async () => {
    vi.useFakeTimers();
    const fetch = vi.fn(() =>
      Promise.resolve(new Response(null, { status: 404 })),
    );
    const { shell } = shellWith(fetch);
    const state = await shell.loadDesktop();
    expect(state.dock.pinned).toEqual(["files"]);
    filesContext(shell);
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("a_sign_in_redirect_while_opening_returns_to_the_deep_link", async () => {
    const { shell, assign } = shellWith(
      () =>
        Promise.resolve(
          new Response(
            JSON.stringify({ type: "urn:stube:problem:step-up-required" }),
            {
              status: 401,
              headers: { "content-type": "application/problem+json" },
            },
          ),
        ),
      { popup: false },
    );
    const link = "/?open=stube:files:file:0190aa00-0000-7000-8000-00000000000f";
    void shell.openLocation(`https://stube.example${link}`);
    await vi.waitFor(() => {
      expect(shell.reauthRequest()?.purpose).toBe("step_up");
    });
    shell.reauthRequest()?.answer(true);
    await vi.waitFor(() => {
      expect(assign).toHaveBeenCalledWith(
        expect.stringContaining(`&return_to=${encodeURIComponent(link)}`),
      );
    });
  });
});
