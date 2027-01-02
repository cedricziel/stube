import type { ModuleContext, Playing, Route, WindowHandle } from "@stube/sdk";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ManifestModule } from "../src/boot/types.ts";
import {
  createModuleContext,
  type ModuleServices,
} from "../src/context/context.ts";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";
import { filesFixture } from "./fixtures.ts";

const files = filesFixture();
const notes: ManifestModule = {
  ...files,
  id: "notes",
  surface: { ...files.surface, nav: { name: "Notes", icon: "notes" } },
  bundle: {
    ...files.bundle,
    windows: { multi: false },
  },
};

function setup() {
  let n = 0;
  const toasts = new Toasts();
  const windows = new Windows({
    area: { width: 1440, height: 900 },
    newId: () => `w_${String(++n)}`,
    toasts,
  });
  const services = {
    toast: (message: string) => {
      toasts.show(message);
    },
  } as unknown as ModuleServices;
  const contexts = new Map<string, ModuleContext>();
  const contextOf = (id: string, signal = new AbortController().signal) => {
    const ctx = createModuleContext({
      windows,
      windowId: id,
      services,
      signal,
    });
    contexts.set(id, ctx);
    return ctx;
  };
  return { windows, toasts, contextOf };
}

const song = (title = "Moss", cover: string | null = null): Playing => ({
  title,
  by: "Orchid Relay",
  cover,
  paused: false,
  toggle: vi.fn(),
  show: vi.fn(),
});

describe("what a window plays", () => {
  it("shows_on_a_desktop_as_long_as_there_is_a_song", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(notes) ?? "";
    const ctx = contextOf(id);
    expect(windows.playing).toBeNull();
    ctx.window.setPlaying?.(song());
    expect(windows.playing).toMatchObject({ id, sound: { title: "Moss" } });
    windows.open(files);
    expect(windows.playing?.id).toBe(id);
    ctx.window.setPlaying?.(null);
    expect(windows.playing).toBeNull();
  });

  it("shows_on_a_phone_only_while_its_window_is_not_in_front", () => {
    const { windows, contextOf } = setup();
    windows.setCompact(true);
    const id = windows.open(notes) ?? "";
    contextOf(id).window.setPlaying?.(song());
    expect(windows.playing).toBeNull();
    windows.showHome();
    expect(windows.playing?.id).toBe(id);
    windows.focus(id);
    expect(windows.playing).toBeNull();
    windows.open(files);
    expect(windows.playing?.id).toBe(id);
  });

  it("ends_with_its_window_without_a_word_from_the_module", async () => {
    const { windows, contextOf } = setup();
    const id = windows.open(notes) ?? "";
    const ctx = contextOf(id);
    ctx.window.setPlaying?.(song());
    await windows.close(id);
    expect(windows.playing).toBeNull();
    ctx.window.setPlaying?.(song());
    expect(windows.playing).toBeNull();
  });

  it("ends_when_the_module_ends_or_is_turned_off", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(notes) ?? "";
    const mounted = new AbortController();
    const ctx = contextOf(id, mounted.signal);
    ctx.window.setPlaying?.(song());
    mounted.abort();
    expect(windows.playing).toBeNull();
    ctx.window.setPlaying?.(song());
    expect(windows.playing).toBeNull();

    const again = contextOf(id);
    again.window.setPlaying?.(song());
    expect(windows.playing).not.toBeNull();
    windows.turnOff("notes");
    expect(windows.playing).toBeNull();
    again.window.setPlaying?.(song());
    expect(windows.playing).toBeNull();
  });

  it("is_not_ended_by_an_earlier_mount_or_another_window", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(notes) ?? "";
    const earlier = new AbortController();
    contextOf(id, earlier.signal).window.setPlaying?.(song("Fern"));
    contextOf(id).window.setPlaying?.(song("Moss"));
    earlier.abort();
    const other = contextOf(windows.open(files) ?? "");
    other.window.setPlaying?.(null);
    expect(windows.playing?.sound.title).toBe("Moss");
  });

  it("takes_a_cover_only_from_this_server", () => {
    const location = new URL("https://stube.test/app/music");
    vi.stubGlobal("location", location);
    const { windows, contextOf } = setup();
    const ctx = contextOf(windows.open(notes) ?? "");
    const shown = (cover: string) => {
      ctx.window.setPlaying?.(song("Moss", cover));
      return windows.playing?.cover;
    };
    const own = `${location.origin}/api/music/v1/artwork/1?size=128`;
    expect(shown(own)).toBe(own);
    expect(shown("/api/music/v1/artwork/1")).toBe(
      `${location.origin}/api/music/v1/artwork/1`,
    );
    for (const foreign of [
      "https://example.org/cover.png",
      "//example.org/cover.png",
      "data:image/gif;base64,x",
      `blob:${location.origin}/1`,
      "javascript:alert(1)",
      "http://[",
    ])
      expect(shown(foreign), foreign).toBeNull();
    expect(windows.playing?.sound.title).toBe("Moss");
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });
});

describe("module context", () => {
  it("desktop_geometry_returns_after_narrow_resize", () => {
    const { windows } = setup();
    const id = windows.open(files) ?? "";
    const original = windows.desktop.windows[0]?.rect;

    windows.resizeArea({ width: 500, height: 300 });
    expect(windows.desktop.windows[0]?.rect.width).toBeLessThan(
      original?.width ?? 0,
    );

    windows.resizeArea({ width: 1440, height: 900 });
    expect(windows.desktop.windows[0]?.rect).toEqual(original);

    windows.setCompact(true);
    windows.resizeArea({ width: 390, height: 700 });
    windows.setCompact(false);
    windows.resizeArea({ width: 700, height: 700 });
    expect(windows.desktop.windows[0]?.rect.width).toBeLessThan(
      original?.width ?? 0,
    );
    windows.resizeArea({ width: 1440, height: 900 });
    expect(windows.desktop.windows[0]?.rect).toEqual(original);
    expect(windows.entries().map((entry) => entry.id)).toEqual([id]);
  });

  it("route_is_module_relative", () => {
    const { windows, contextOf } = setup();
    const deep = windows.open(files, {
      route: "/files/folder/a%20b?sort=name",
    });
    const root = windows.open(files, { route: "/files", newWindow: true });
    const ctx = contextOf(deep ?? "");
    expect(ctx.route.path).toBe("/folder/a%20b");
    expect(ctx.route.query.get("sort")).toBe("name");
    expect(ctx.basePath).toBe("/app/files");
    expect(contextOf(root ?? "").route.path).toBe("/");
  });

  it("open_normalises_routes_and_keeps_them_in_the_module", () => {
    const { windows } = setup();
    const routeOf = (route: string) =>
      windows.get(windows.open(files, { route, newWindow: true }) ?? "")?.route;
    expect(routeOf("/files/a/../b c?x=1")).toBe("/files/b%20c?x=1");
    expect(routeOf("/files/../photos/x")).toBe("/files");
    expect(routeOf("//files/x")).toBe("/files");
  });

  it("navigate_updates_route_and_deep_link", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(files) ?? "";
    const ctx = contextOf(id);
    const seen: Route[] = [];
    ctx.onRouteChange((route) => seen.push(route));
    ctx.navigate("/folder/x1?view=grid");
    expect(ctx.route.path).toBe("/folder/x1");
    expect(seen.map((r) => [r.path, r.query.get("view")])).toEqual([
      ["/folder/x1", "grid"],
    ]);
    expect(windows.deepLink()).toBe("/app/files/folder/x1?view=grid");
    ctx.navigate("/");
    expect(windows.deepLink()).toBe("/app/files");
  });

  it("deep_link_follows_the_focused_window", () => {
    const { windows, contextOf } = setup();
    const first = windows.open(files, { route: "/files/folder/one" }) ?? "";
    windows.open(files, { route: "/files/folder/two", newWindow: true });
    expect(windows.deepLink()).toBe("/app/files/folder/two");
    contextOf(first).window.focus();
    expect(windows.deepLink()).toBe("/app/files/folder/one");
    windows.minimise(first);
    expect(windows.deepLink()).toBe("/app/files/folder/two");
  });

  it("refuses_paths_that_leave_the_module", () => {
    const { windows, contextOf } = setup();
    const ctx = contextOf(windows.open(files) ?? "");
    for (const path of ["folder/x", "//evil.example/", "https://evil.example"])
      expect(() => {
        ctx.navigate(path);
      }).toThrow(TypeError);
    expect(windows.deepLink()).toBe("/app/files");
  });

  it("title_and_badge_reach_the_window_and_document", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(files) ?? "";
    expect(windows.get(id)?.title).toBe("Files");
    expect(windows.documentTitle()).toBe("Files · Stube");
    const ctx = contextOf(id);
    ctx.window.setTitle("Holidays");
    ctx.window.setBadge(3);
    expect(windows.get(id)).toMatchObject({ title: "Holidays", badge: 3 });
    expect(windows.documentTitle()).toBe("Holidays · Stube");
    windows.minimise(id);
    expect(windows.documentTitle()).toBe("Stube");
  });

  it("window_handle_reports_state_changes", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(files) ?? "";
    const handle = contextOf(id).window;
    const states: [boolean, string][] = [];
    handle.onStateChange((w: WindowHandle) =>
      states.push([w.focused, w.state]),
    );
    windows.toggleMaximise(id);
    windows.open(files, { newWindow: true });
    windows.setTitle(id, "unrelated change");
    windows.minimise(id);
    expect(states).toEqual([
      [true, "maximized"],
      [false, "maximized"],
      [false, "minimized"],
    ]);
    expect(handle.presentation).toBe("window");
  });

  it("close_guard_false_keeps_window", async () => {
    const { windows, contextOf } = setup();
    const id = windows.open(notes) ?? "";
    const ctx = contextOf(id);
    const guard = vi.fn(() => Promise.resolve(false));
    const stop = ctx.window.onBeforeClose(guard);
    await expect(windows.close(id)).resolves.toBe(false);
    expect(windows.get(id)).toBeDefined();
    stop();
    ctx.window.close();
    await vi.waitFor(() => {
      expect(windows.get(id)).toBeUndefined();
    });
    expect(guard).toHaveBeenCalledTimes(1);
  });

  it("leaving_the_page_asks_every_close_guard", async () => {
    const { windows, contextOf } = setup();
    const a = windows.open(notes) ?? "";
    const b = windows.open(files) ?? "";
    contextOf(a).window.onBeforeClose(() => true);
    const stop = contextOf(b).window.onBeforeClose(() => false);
    await expect(windows.mayLeave()).resolves.toBe(false);
    stop();
    await expect(windows.mayLeave()).resolves.toBe(true);
    expect(windows.entries()).toHaveLength(2);
  });

  it("listeners_end_with_the_mount_signal", () => {
    const { windows, contextOf } = setup();
    const id = windows.open(files) ?? "";
    const mount = new AbortController();
    const ctx = contextOf(id, mount.signal);
    const onRoute = vi.fn();
    const guard = vi.fn(() => false);
    ctx.onRouteChange(onRoute);
    ctx.window.onBeforeClose(guard);
    mount.abort();
    expect(ctx.signal.aborted).toBe(true);
    ctx.navigate("/folder/x");
    expect(onRoute).not.toHaveBeenCalled();
    return expect(windows.close(id)).resolves.toBe(true);
  });

  it("single_window_app_is_focused_not_reopened", () => {
    const { windows } = setup();
    const id = windows.open(notes);
    windows.open(files);
    expect(windows.open(notes, { newWindow: true })).toBe(id);
    expect(windows.desktop.windows.map((w) => w.id)).toEqual([id, "w_2"]);
  });

  it("twenty_fifth_window_toasts_the_limit", () => {
    const { windows, toasts } = setup();
    for (let i = 0; i < 24; i++) windows.open(files, { newWindow: true });
    expect(windows.open(files, { newWindow: true })).toBeNull();
    expect(toasts.list.map((t) => t.message)).toEqual([
      "Close a window to open another one; 24 is the limit.",
    ]);
  });

  it("toast_queues_messages_until_dismissed", () => {
    const { windows, contextOf, toasts } = setup();
    const changes = vi.fn();
    toasts.subscribe(changes);
    contextOf(windows.open(files) ?? "").toast("Saved");
    expect(toasts.list).toMatchObject([{ message: "Saved", kind: "info" }]);
    toasts.dismiss(toasts.list[0]?.id ?? -1);
    expect(toasts.list).toEqual([]);
    expect(changes).toHaveBeenCalledTimes(2);
  });
});
