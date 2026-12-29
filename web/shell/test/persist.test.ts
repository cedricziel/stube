import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createApi } from "../src/context/api.ts";
import {
  type DesktopState,
  loadDesktop,
  Persistence,
  restoreDesktop,
  snapshot,
} from "../src/desktop/persist.ts";
import { systemModules } from "../src/system.ts";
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
      origin: "https://stube.test",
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

class MemoryStorage {
  #values = new Map<string, string>();

  get length(): number {
    return this.#values.size;
  }

  clear(): void {
    this.#values.clear();
  }

  getItem(key: string): string | null {
    return this.#values.get(key) ?? null;
  }

  key(index: number): string | null {
    return [...this.#values.keys()][index] ?? null;
  }

  removeItem(key: string): void {
    this.#values.delete(key);
  }

  setItem(key: string, value: string): void {
    this.#values.set(key, value);
  }
}

const windowSession = (
  storage = new MemoryStorage(),
  householdId = "home",
  accountId = "account-a",
) => ({
  storage,
  accountId,
  householdId,
});

describe("desktop persistence", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, "error").mockImplementation(() => undefined);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("layout_is_scoped_to_tab_and_identity_and_survives_reload", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const storage = new MemoryStorage();
    const session = windowSession(storage);
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
      session,
    });
    persistence.start();

    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    const server = api(() => json({ ...base, windows: [stored("/legacy")] }));
    const reloaded = await loadDesktop(server.api, { session });
    const newTab = await loadDesktop(server.api, {
      session: windowSession(),
    });
    const otherHousehold = await loadDesktop(server.api, {
      session: windowSession(storage, "garden"),
    });
    const otherAccount = await loadDesktop(server.api, {
      session: windowSession(storage, "home", "account-b"),
    });

    expect(reloaded?.windows.map((w) => w.id)).toEqual(["w_1"]);
    expect(newTab?.windows).toEqual([]);
    expect(otherHousehold?.windows).toEqual([]);
    expect(otherAccount?.windows).toEqual([]);
    expect(puts(fetch)).toHaveLength(0);
  });

  it("legacy_server_layout_is_ignored", async () => {
    const { api: client } = api(() =>
      json({ ...base, windows: [stored("/legacy")], order: ["w_stored"] }),
    );

    await expect(loadDesktop(client)).resolves.toMatchObject({
      windows: [],
      order: [],
      focused: null,
    });
  });

  it("server_persists_only_dock_and_appearance", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const storage = new MemoryStorage();
    const session = windowSession(storage);
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: page(),
      session,
    });
    persistence.start();
    windows.open(filesFixture());
    persistence.update({
      ...base,
      preferences: { ...base.preferences, theme: "light" },
    });
    await vi.advanceTimersByTimeAsync(2000);

    const [[, init]] = puts(fetch) as [[string, RequestInit]];
    const body = JSON.parse(init.body as string) as DesktopState;
    expect(body).toMatchObject({
      windows: [],
      order: [],
      focused: null,
      dock: base.dock,
      preferences: { ...base.preferences, theme: "light" },
    });
    expect(storage.length).toBe(1);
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

    // Window changes stay in this tab and do not create another server write.
    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(1);
  });

  it("does_not_save_an_unchanged_layout", async () => {
    const windows = windowsFixture();
    const storage = new MemoryStorage();
    new Persistence({
      api: api(() => new Response(null, { status: 204 })).api,
      windows,
      state: base,
      document: page(),
      session: windowSession(storage),
    }).start();
    const id = windows.open(filesFixture()) ?? "";
    await vi.advanceTimersByTimeAsync(2000);
    const before = storage.getItem("stube-window-layout:v1:account-a:home");
    windows.setTitle(id, "Holiday");
    await vi.advanceTimersByTimeAsync(2000);
    expect(storage.getItem("stube-window-layout:v1:account-a:home")).toBe(
      before,
    );
  });

  it("saves_on_visibility_hidden_with_keepalive", async () => {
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
    persistence.update({
      ...base,
      preferences: { ...base.preferences, theme: "light" },
    });

    doc.hide();
    await vi.advanceTimersByTimeAsync(0);
    expect(puts(fetch)).toHaveLength(1);
    expect(puts(fetch)[0]?.[1]).toMatchObject({ keepalive: true });

    // The debounced save has nothing left to do.
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(1);
  });

  it("saves_the_tab_layout_while_compact", async () => {
    const windows = windowsFixture();
    const storage = new MemoryStorage();
    const persistence = new Persistence({
      api: api(() => new Response(null, { status: 204 })).api,
      windows,
      state: base,
      document: page(),
      session: windowSession(storage),
    });
    persistence.start();
    windows.setCompact(true);
    windows.open(filesFixture());
    await vi.advanceTimersByTimeAsync(2000);
    expect(storage.length).toBe(1);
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
      [...manifestFixture.modules, ...systemModules()],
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

  it("viewport_clamp_does_not_replace_tab_geometry", async () => {
    const windows = windowsFixture();
    const { fetch, api: client } = api(
      () => new Response(null, { status: 204 }),
    );
    const storage = new MemoryStorage();
    const session = windowSession(storage);
    const saved = {
      ...base,
      windows: [{ ...stored("/files"), w: 1200 }],
      order: ["w_stored"],
    };
    storage.setItem(
      "stube-window-layout:v1:account-a:home",
      JSON.stringify({
        v: 1,
        account: session.accountId,
        household: session.householdId,
        windows: saved.windows,
        order: saved.order,
        focused: null,
      }),
    );
    const persistence = new Persistence({
      api: client,
      windows,
      state: { ...base, ...saved },
      document: page(),
      session,
    });
    restoreDesktop(windows, saved, manifestFixture.modules);
    persistence.start();
    windows.resizeArea({ width: 900, height: 700 });
    await vi.advanceTimersByTimeAsync(2000);
    expect(puts(fetch)).toHaveLength(0);
    windows.resizeArea({ width: 1440, height: 900 });
    await vi.advanceTimersByTimeAsync(2000);
    expect(windows.desktop.windows[0]?.rect.width).toBe(1200);
    expect(
      (await loadDesktop(api(() => json(base)).api, { session }))?.windows[0]
        ?.w,
    ).toBe(1200);
  });

  it("a_window_saved_on_a_wider_screen_is_restored_inside_and_keeps_its_place", () => {
    const windows = windowsFixture();
    windows.resizeArea({ width: 900, height: 700 });
    const wide = { ...stored("/files"), x: 800, y: 40, w: 1000, h: 500 };
    restoreDesktop(
      windows,
      { ...base, windows: [wide], order: ["w_stored"] },
      manifestFixture.modules,
    );
    expect(windows.desktop.windows[0]?.rect).toEqual({
      x: 0,
      y: 40,
      width: 900,
      height: 500,
    });

    // Using the narrow window does not give up where it belongs.
    windows.focus("w_stored");
    windows.minimise("w_stored");
    expect(snapshot(windows, base).windows[0]).toMatchObject({
      x: 800,
      w: 1000,
    });
    windows.resizeArea({ width: 1920, height: 900 });
    expect(windows.desktop.windows[0]?.rect).toMatchObject({
      x: 800,
      width: 1000,
    });
  });

  it("a_narrower_browser_moves_a_window_fully_inside_until_it_widens", () => {
    const windows = windowsFixture();
    const id = windows.open(filesFixture()) ?? "";
    windows.update((d) => wm.move(d, id, { x: 1000, y: 40 }, { x: 0, y: 0 }));
    const before = windows.desktop.windows[0]?.rect;

    windows.resizeArea({ width: 900, height: 900 });
    const narrow = windows.desktop.windows[0]?.rect;
    expect((narrow?.x ?? 900) + (narrow?.width ?? 0)).toBeLessThanOrEqual(900);
    windows.focus(id);
    windows.resizeArea({ width: 1440, height: 900 });
    expect(windows.desktop.windows[0]?.rect).toEqual(before);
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
    const persistence = new Persistence({
      api: client,
      windows,
      state: base,
      document: doc,
    });
    persistence.start();
    persistence.update({
      ...base,
      preferences: { ...base.preferences, theme: "light" },
    });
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
    expect(await loadDesktop(api(() => json(state)).api)).toEqual({
      ...state,
      windows: [],
      order: [],
      focused: null,
    });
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
    expect((await loadDesktop(api(() => json(broken)).api))?.windows).toEqual(
      [],
    );
  });
});
