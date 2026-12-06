import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createApi } from "../src/context/api.ts";
import {
  type DesktopState,
  loadDesktop,
  Persistence,
  restoreDesktop,
  snapshot,
} from "../src/desktop/persist.ts";
import { SYSTEM_MODULES } from "../src/system.ts";
import * as wm from "../src/wm/index.ts";
import { filesFixture, manifestFixture, windowsFixture } from "./fixtures.ts";

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type":
        status < 400 ? "application/json" : "application/problem+json",
    },
  });

function api(answer: (path: string, init: RequestInit) => Response) {
  const fetch = vi.fn((path: string, init: RequestInit = {}) =>
    Promise.resolve(answer(path, init)),
  );
  return {
    fetch,
    api: createApi({
      fetch,
      csrfToken: () => "csrf",
      newKey: () => "key-1",
      reauth: () => Promise.resolve(false),
      moduleIds: () => [],
    }),
  };
}

/** A `document` stand-in whose visibility the test sets. */
class Page extends EventTarget {
  visibilityState: DocumentVisibilityState = "visible";
  hide(): void {
    this.visibilityState = "hidden";
    this.dispatchEvent(new Event("visibilitychange"));
  }
}
const page = () => new Page();

const base: DesktopState = {
  v: 1,
  windows: [],
  order: [],
  focused: null,
  dock: { pinned: ["files"], position: "left" },
  preferences: { theme: "dark", contrast: "system", motion: "system" },
};

const stored = (path: string) => ({
  id: "w_stored",
  app: "files",
  route: path,
  x: 40,
  y: 32,
  w: 600,
  h: 400,
  state: "normal" as const,
  snap: null,
});

const puts = (fetch: ReturnType<typeof api>["fetch"]) =>
  fetch.mock.calls.filter(([, init]) => init?.method === "PUT");

describe("desktop persistence", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("debounces_saves_by_2s", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
    });
    persistence.start();

    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(1500);
    windows.open(filesFixture(), { newWindow: true });
    await vi.advanceTimersByTimeAsync(1999);
    expect(puts(fetch)).toHaveLength(0);

    await vi.advanceTimersByTimeAsync(1);
    expect(puts(fetch)).toHaveLength(1);
    const [[path, init]] = puts(fetch) as [[string, RequestInit]];
    expect(path).toBe("/api/v1/ui/desktop");
    const body = JSON.parse(init.body as string) as DesktopState;
    expect(body.windows.map((w) => w.id)).toEqual(["w_1", "w_2"]);
    expect(body.order).toEqual(["w_2", "w_1"]);
    expect(body.focused).toBe("w_2");
    expect(body.dock).toEqual(base.dock);
    expect(body.preferences).toEqual(base.preferences);
    expect(new Headers(init.headers).get("X-Stube-CSRF")).toBe("csrf");
  });

  it("update_saves_the_new_preferences_after_2s", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
    });
    persistence.start();
    persistence.update({
      ...base,
      preferences: { ...base.preferences, theme: "light" },
    });
    await vi.advanceTimersByTimeAsync(1999);
    expect(puts(fetch)).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(1);
    const [[, init]] = puts(fetch) as [[string, RequestInit]];
    const body = JSON.parse(init.body as string) as DesktopState;
    expect(body.preferences.theme).toBe("light");

    // Later layout changes keep the new preferences.
    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    const [, [, later]] = puts(fetch) as [unknown, [string, RequestInit]];
    expect(
      (JSON.parse(later.body as string) as DesktopState).preferences.theme,
    ).toBe("light");
  });

  it("does_not_save_an_unchanged_layout", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
    }).start();
    const id = windows.open(filesFixture()) ?? "";
    await vi.advanceTimersByTimeAsync(2000);
    // A title or badge is not part of the stored state.
    windows.setTitle(id, "Holiday");
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(1);
  });

  it("saves_on_visibility_hidden_with_keepalive", async () => {
    const windows = windowsFixture();
    const doc = page();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    new Persistence({
      api: client,
      windows,
      state: base,
      document: doc,
    }).start();
    windows.open(filesFixture());

    doc.hide();
    await vi.advanceTimersByTimeAsync(0);
    expect(puts(fetch)).toHaveLength(1);
    expect(puts(fetch)[0]?.[1]).toMatchObject({ keepalive: true });

    // The debounced save has nothing left to do.
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(1);
  });

  it("pausing_stops_saving", async () => {
    const windows = windowsFixture();
    const doc = page();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: doc,
    });
    persistence.start();
    persistence.paused = true;
    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    doc.hide();
    await vi.advanceTimersByTimeAsync(0);
    expect(puts(fetch)).toHaveLength(0);
  });

  it("restore_keeps_system_app_windows", () => {
    const windows = windowsFixture();
    restoreDesktop(
      windows,
      {
        ...base,
        windows: [
          {
            ...stored("/system:settings/sessions"),
            id: "w_settings",
            app: "system:settings",
          },
        ],
        order: ["w_settings"],
        focused: "w_settings",
      },
      [...manifestFixture.modules, ...SYSTEM_MODULES],
    );
    expect(windows.entries().map((e) => [e.id, e.route])).toEqual([
      ["w_settings", "/system:settings/sessions"],
    ]);
  });

  it("restore_drops_unknown_apps", () => {
    const windows = windowsFixture();
    const state: DesktopState = {
      ...base,
      windows: [
        stored("/files/folder/x"),
        { ...stored("/photos"), id: "w_photos", app: "photos" },
        { ...stored("/settings"), id: "w_settings", app: "system:settings" },
        {
          ...stored("/files"),
          id: "w_max",
          x: 2000,
          y: 2000,
          w: 5000,
          h: 300,
          snap: "maximized" as const,
        },
      ],
      order: ["w_photos", "w_max", "w_stored", "w_settings"],
      focused: "w_photos",
    };
    restoreDesktop(windows, state, manifestFixture.modules);

    expect(windows.entries().map((e) => [e.id, e.route])).toEqual([
      ["w_stored", "/files/folder/x"],
      ["w_max", "/files"],
    ]);
    const desktop = windows.desktop;
    expect(desktop.windows.map((w) => w.id)).toEqual(["w_max", "w_stored"]);
    const max = desktop.windows[0];
    expect(max?.snapped?.zone).toBe("maximised");
    expect(max?.rect).toEqual({ x: 0, y: 0, width: 1280, height: 800 });
    // The geometry it returns to is re-clamped to the 1280×800 area.
    expect(max?.snapped?.restore.width).toBe(1280);
    expect(max?.snapped?.restore.x).toBeLessThanOrEqual(1280 - 64);
    expect(desktop.windows[1]?.rect).toEqual({
      x: 40,
      y: 32,
      width: 600,
      height: 400,
    });
  });

  it("restore_round_trips_minimised_and_snapped_windows", () => {
    const windows = windowsFixture();
    const a = windows.open(filesFixture()) ?? "";
    const b = windows.open(filesFixture(), { newWindow: true }) ?? "";
    const c = windows.open(filesFixture(), { newWindow: true }) ?? "";
    windows.update((d) => wm.snap(d, a, "left"));
    windows.toggleMaximise(b);
    windows.minimise(b);
    windows.minimise(c);
    const saved = JSON.parse(
      JSON.stringify(snapshot(windows, base)),
    ) as DesktopState;

    const again = windowsFixture();
    restoreDesktop(again, saved, manifestFixture.modules);
    expect(again.desktop.windows).toEqual(windows.desktop.windows);
  });

  it("a_smaller_viewport_alone_does_not_save", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    restoreDesktop(
      windows,
      { ...base, windows: [{ ...stored("/files"), w: 1200 }] },
      manifestFixture.modules,
    );
    new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
    }).start();
    windows.update((d) => wm.setArea(d, { width: 900, height: 700 }));
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(0);
  });

  it("a_resize_after_a_failed_save_does_not_drop_the_change", async () => {
    const windows = windowsFixture();
    let status = 503;
    const { fetch, api: client } = api(() => new Response(null, { status }));
    const document = page();
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document,
    });
    persistence.start();
    persistence.update({
      ...base,
      preferences: { ...base.preferences, theme: "light" },
    });
    await vi.advanceTimersByTimeAsync(2000);
    status = 204;
    windows.update((d) => wm.setArea(d, { width: 900, height: 700 }));
    document.hide();
    await vi.advanceTimersByTimeAsync(0);
    const last = puts(fetch).at(-1) as [string, RequestInit];
    expect(puts(fetch)).toHaveLength(2);
    expect(
      (JSON.parse(last[1].body as string) as DesktopState).preferences.theme,
    ).toBe("light");
  });

  it("a_save_running_when_the_page_hides_is_not_repeated", async () => {
    const windows = windowsFixture();
    const doc = page();
    let answer: (r: Response) => void = () => undefined;
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    fetch.mockImplementationOnce(
      () => new Promise<Response>((resolve) => (answer = resolve)),
    );
    new Persistence({
      api: client,
      windows,
      state: base,
      document: doc,
    }).start();
    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    doc.hide();
    answer(new Response(null, { status: 204 }));
    await vi.advanceTimersByTimeAsync(0);
    expect(puts(fetch)).toHaveLength(1);
    expect(puts(fetch)[0]?.[1]).toMatchObject({ keepalive: true });
  });

  it("restore_keeps_one_window_of_a_single_window_app", () => {
    const windows = windowsFixture();
    const files = filesFixture();
    const single = {
      ...files,
      id: "notes",
      bundle: files.bundle && { ...files.bundle, windows: { multi: false } },
    };
    restoreDesktop(
      windows,
      {
        ...base,
        windows: [
          { ...stored("/notes/a"), id: "w_old", app: "notes" },
          { ...stored("/notes/b"), id: "w_new", app: "notes" },
        ],
        order: ["w_new", "w_old"],
      },
      [single],
    );
    expect(windows.entries().map((e) => e.id)).toEqual(["w_new"]);
  });

  it("loads_the_state_or_null_when_unreadable", async () => {
    const state = { ...base, windows: [stored("/files")], order: ["w_stored"] };
    expect(await loadDesktop(api(() => json(state)).api)).toEqual(state);
    expect(
      await loadDesktop(
        api(() =>
          json(
            { type: "urn:stube:problem:not-found", title: "Not found" },
            404,
          ),
        ).api,
      ),
    ).toBeNull();
    expect(await loadDesktop(api(() => json({ v: 2 })).api)).toBeNull();
    const broken = {
      ...state,
      windows: [null, { ...stored("/x"), w: "9" }, stored("/files")],
    };
    expect((await loadDesktop(api(() => json(broken)).api))?.windows).toEqual([
      stored("/files"),
    ]);
  });
});
