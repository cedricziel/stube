import { afterEach, describe, expect, it, vi } from "vitest";
import { type Page, syncLocation } from "../src/desktop/deeplink.ts";
import type { DesktopState } from "../src/desktop/persist.ts";
import type { SettingsContext } from "@stube/system/settings";
import { SYSTEM_MODULES } from "../src/system.ts";
import { filesFixture, shellFixture, windowsFixture } from "./fixtures.ts";

/** A page whose history lives in memory; `back` fires `popstate` like a browser. */
function pageFixture() {
  const entries: { state: unknown; url: string }[] = [
    { state: null, url: "/" },
  ];
  let at = 0;
  const popped = new Set<(event: { state: unknown }) => void>();
  const location = { pathname: "/", search: "" };
  const go = (index: number): void => {
    at = index;
    const url = new URL(entries[at]?.url ?? "/", "http://stube.test");
    location.pathname = url.pathname;
    location.search = url.search;
  };
  const page: Page = {
    location,
    history: {
      get state() {
        return entries[at]?.state ?? null;
      },
      pushState(state: unknown, _: string, url: string) {
        entries.splice(at + 1, Infinity, { state, url });
        go(at + 1);
      },
      replaceState(state: unknown, _: string, url: string) {
        entries[at] = { state, url };
        go(at);
      },
    },
    document: { title: "" },
    addEventListener: (_, cb) => popped.add(cb),
    removeEventListener: (_, cb) => popped.delete(cb),
  };
  const back = (): void => {
    go(at - 1);
    for (const cb of popped) cb({ state: entries[at]?.state ?? null });
  };
  return { page, back, length: () => entries.length };
}

afterEach(() => {
  vi.useRealTimers();
});

describe("compact mode", () => {
  it("back_returns_to_previous_screen", () => {
    const windows = windowsFixture();
    const { page, back } = pageFixture();
    const home = vi.fn();
    syncLocation(windows, page, { compact: () => true, onhome: home });
    const files = filesFixture();
    const first = windows.open(files, { newWindow: true }) ?? "";
    windows.navigate(first, "/folder/a");
    const second = windows.open(files, { newWindow: true }) ?? "";
    expect(windows.focusedEntry()?.id).toBe(second);

    back();
    expect(windows.focusedEntry()?.id).toBe(first);
    expect(windows.focusedEntry()?.route).toBe("/files/folder/a");
    back();
    expect(windows.focusedEntry()?.route).toBe("/files");
    back();
    expect(home).toHaveBeenCalledOnce();
  });

  it("replacing_navigation_and_page_load_add_no_entries", () => {
    const windows = windowsFixture();
    const { page, length } = pageFixture();
    const id = windows.open(filesFixture()) ?? "";
    syncLocation(windows, page, { compact: () => true });
    expect(length()).toBe(1);
    windows.navigate(id, "/search?q=a", true);
    windows.navigate(id, "/search?q=ab", true);
    expect(length()).toBe(1);
    expect(page.location.search).toBe("?q=ab");
  });

  it("back_to_a_closed_window_shows_the_app_on_screen", async () => {
    const windows = windowsFixture();
    const { page, back } = pageFixture();
    const home = vi.fn();
    syncLocation(windows, page, { compact: () => true, onhome: home });
    const files = filesFixture();
    const first = windows.open(files, { newWindow: true }) ?? "";
    windows.navigate(first, "/folder/a");
    const second = windows.open(files, { newWindow: true }) ?? "";
    await windows.close(second);
    back();
    expect(home).toHaveBeenCalledOnce();
    expect(page.location.pathname).toBe("/app/files/folder/a");
  });

  it("presentation_changes_are_reported_to_the_window", () => {
    const windows = windowsFixture();
    const id = windows.open(filesFixture()) ?? "";
    const changed = vi.fn();
    windows.onState(id, changed);
    windows.setCompact(true);
    expect(changed).toHaveBeenCalledOnce();
  });

  it("desktop_width_replaces_the_history_entry", () => {
    const windows = windowsFixture();
    const { page, length } = pageFixture();
    syncLocation(windows, page);
    windows.open(filesFixture());
    expect(page.location.pathname).toBe("/app/files");
    expect(length()).toBe(1);
  });

  it("windows_are_fullscreen_in_compact_mode", () => {
    const { shell } = shellFixture(() => Promise.resolve(new Response()));
    const id = shell.windows.open(filesFixture()) ?? "";
    const ctx = shell.context(id, new AbortController().signal);
    expect(ctx.window.presentation).toBe("window");
    shell.setCompact(true);
    expect(ctx.window.presentation).toBe("fullscreen");
  });

  it("does_not_save_desktop", async () => {
    vi.useFakeTimers();
    const stored: DesktopState = {
      v: 1,
      windows: [],
      order: [],
      focused: null,
      dock: { pinned: [], position: "bottom" },
      preferences: { theme: "system", contrast: "system", motion: "system" },
    };
    const fetch = vi.fn((_: string, init?: RequestInit) =>
      Promise.resolve(
        init?.method === "PUT"
          ? new Response(null, { status: 204 })
          : Response.json(stored),
      ),
    );
    const { shell } = shellFixture(fetch);
    shell.setCompact(true);
    await shell.loadDesktop();
    shell.windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetch).toHaveBeenCalledTimes(1);

    // Back at desktop width, the windows opened on the phone are kept.
    shell.setCompact(false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenLastCalledWith(
      "/api/v1/ui/desktop",
      expect.objectContaining({ method: "PUT" }),
    );
  });

  it("appearance_saves_on_the_phone_without_the_layout", async () => {
    vi.useFakeTimers();
    const stored: DesktopState = {
      v: 1,
      windows: [],
      order: [],
      focused: null,
      dock: { pinned: [], position: "left" },
      preferences: { theme: "system", contrast: "system", motion: "system" },
    };
    const fetch = vi.fn((_: string, init?: RequestInit) =>
      Promise.resolve(
        init?.method === "PUT"
          ? new Response(null, { status: 204 })
          : Response.json(stored),
      ),
    );
    const { shell } = shellFixture(fetch);
    shell.setCompact(true);
    await shell.loadDesktop();
    const settings = SYSTEM_MODULES.find((m) => m.id === "system:settings");
    if (!settings) throw new Error("no Settings app");
    const ctx = shell.context(
      shell.windows.open(settings) ?? "",
      new AbortController().signal,
    ) as SettingsContext;
    ctx.appearance?.set({ theme: "dark" });
    await vi.advanceTimersByTimeAsync(2000);

    const put = fetch.mock.calls.find(([, init]) => init?.method === "PUT");
    const sent = put?.[1]?.body;
    if (typeof sent !== "string") throw new Error("no desktop PUT");
    const body = JSON.parse(sent) as DesktopState;
    expect(body.preferences.theme).toBe("dark");
    expect(body.dock.position).toBe("left");
    // The Settings window opened on the phone stays out of the stored layout.
    expect(body.windows).toEqual([]);
  });
});
