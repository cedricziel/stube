import { afterEach, describe, expect, it, vi } from "vitest";
import { type Page, syncLocation } from "../src/desktop/deeplink.ts";
import type { DesktopState } from "../src/desktop/persist.ts";
import type { SettingsContext } from "@stube/system/settings";
import { systemModules } from "../src/system.ts";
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
      back: () => void asked.push(back),
    },
    document: { title: "" },
    addEventListener: (_, cb) => popped.add(cb),
    removeEventListener: (_, cb) => popped.delete(cb),
  };
  const back = (): void => {
    go(at - 1);
    for (const cb of popped) cb({ state: entries[at]?.state ?? null });
  };
  /** What a page asks for happens later, as in a browser. */
  const asked: (() => void)[] = [];
  const settle = (): void => {
    for (const step of asked.splice(0)) step();
  };
  return { page, back, settle, length: () => entries.length };
}

afterEach(() => {
  vi.useRealTimers();
});

describe("compact mode", () => {
  it("replacing_with_the_route_before_is_a_step_back", () => {
    const windows = windowsFixture();
    const { page, back, settle, length } = pageFixture();
    const home = vi.fn();
    syncLocation(windows, page, { compact: () => true, onhome: home });
    const files = filesFixture();
    const first = windows.open(files, { newWindow: true }) ?? "";
    for (let n = 0; n < 3; n++) {
      windows.navigate(first, "/form");
      windows.navigate(first, "/", true);
      // A change before the browser went back adds no step.
      windows.setTitle(first, `Files ${String(n)}`);
      settle();
      expect(page.location.pathname).toBe("/app/files");
    }
    expect(page.document.title).toContain("Files 2");
    // The entry of the closed form is only ahead, never behind.
    expect(length()).toBe(3);

    // A form that opens again before the browser went back has its step.
    windows.navigate(first, "/form");
    windows.navigate(first, "/", true);
    windows.navigate(first, "/form");
    settle();
    expect(page.location.pathname).toBe("/app/files/form");
    back();
    expect(windows.focusedEntry()?.route).toBe("/files");
    back();
    expect(home).toHaveBeenCalledOnce();
  });

  it("back_from_a_form_after_another_app_returns_to_its_own_page", () => {
    const windows = windowsFixture();
    const { page, back, settle } = pageFixture();
    syncLocation(windows, page, { compact: () => true });
    const files = filesFixture();
    const first = windows.open(files, { newWindow: true }) ?? "";
    windows.navigate(first, "/form");
    windows.navigate(first, "/", true);
    settle();
    const second = windows.open(files, { newWindow: true }) ?? "";
    windows.focus(first);
    windows.navigate(first, "/form");
    back();
    expect(windows.focusedEntry()?.id).toBe(first);
    expect(windows.focusedEntry()?.route).toBe("/files");
    back();
    expect(windows.focusedEntry()?.id).toBe(second);
  });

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

  it("keeps_window_layout_in_the_tab_session", async () => {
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
    const { shell, windowStorage } = shellFixture(fetch);
    shell.setCompact(true);
    await shell.loadDesktop();
    shell.windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(windowStorage.length).toBe(1);

    shell.setCompact(false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(shell.windows.entries()).toHaveLength(1);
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
    const settings = systemModules().find((m) => m.id === "system:settings");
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
