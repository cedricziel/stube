import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Manifest } from "../src/boot/types.ts";
import { Toasts } from "../src/context/toasts.ts";
import { ManifestWatch } from "../src/desktop/updates.ts";
import { filesFixture, manifestFixture, windowsFixture } from "./fixtures.ts";

class Page extends EventTarget {
  visibilityState: DocumentVisibilityState = "visible";
  set(state: DocumentVisibilityState): void {
    this.visibilityState = state;
    this.dispatchEvent(new Event("visibilitychange"));
  }
}

const notes = {
  ...filesFixture(),
  id: "notes",
  surface: { ...filesFixture().surface, nav: { name: "Notes", icon: "notes" } },
};
const before: Manifest = {
  ...manifestFixture,
  modules: [filesFixture(), notes],
};

function setup(answers: (Manifest | 304)[]) {
  const toasts = new Toasts();
  const windows = windowsFixture();
  const reload = vi.fn();
  const page = new Page();
  const fetch = vi.fn<(input: string, init?: RequestInit) => Promise<Response>>(
    () => {
      const next = answers.shift() ?? 304;
      return Promise.resolve(
        next === 304
          ? new Response(null, { status: 304 })
          : Response.json(next, { headers: { etag: `"${next.build}"` } }),
      );
    },
  );
  const watch = new ManifestWatch({
    fetch,
    manifest: before,
    windows,
    toasts,
    reload,
    document: page,
  });
  return { watch, toasts, windows, reload, page, fetch };
}

describe("update detection", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("changed_build_shows_reload_notice_without_reloading", async () => {
    const { watch, toasts, reload } = setup([
      { ...before, build: "b3:new" },
      { ...before, build: "b3:newer" },
    ]);
    await watch.check();
    await watch.check();
    await watch.check();
    expect(reload).not.toHaveBeenCalled();
    expect(toasts.list).toHaveLength(1);
    const [notice] = toasts.list;
    expect(notice?.message).toBe("Stube was updated.");
    notice?.action?.run();
    expect(reload).toHaveBeenCalledOnce();
  });

  it("removed_module_marks_windows_turned_off", async () => {
    const { watch, windows } = setup([
      { ...before, modules: [filesFixture()] },
    ]);
    const kept = windows.open(filesFixture()) ?? "";
    const gone = windows.open(notes) ?? "";
    await watch.check();
    expect(windows.get(gone)?.turnedOff).toBe(true);
    expect(windows.get(kept)?.turnedOff).toBe(false);

    // Later windows of the app open turned off too.
    windows.open(notes, { newWindow: true });
    expect(windows.entries().filter((e) => e.turnedOff)).toHaveLength(2);

    // A turned-off window closes without asking its guards.
    windows.guard(gone, () => false);
    expect(await windows.close(gone)).toBe(true);
  });

  it("a_newer_build_shows_the_notice_again", async () => {
    const { watch, toasts } = setup([
      { ...before, build: "b3:new" },
      { ...before, build: "b3:newer" },
    ]);
    await watch.check();
    toasts.dismiss(toasts.list[0]?.id ?? 0);
    await watch.check();
    expect(toasts.list.map((t) => t.message)).toEqual(["Stube was updated."]);
  });

  it("sends_the_last_etag", async () => {
    const { watch, fetch } = setup([{ ...before, build: "b3:new" }]);
    await watch.check();
    await watch.check();
    expect(
      new Headers(fetch.mock.calls[1]?.[1]?.headers).get("if-none-match"),
    ).toBe('"b3:new"');
  });

  it("checks_every_30_minutes_and_after_5_minutes_hidden", async () => {
    const { watch, fetch, page } = setup([]);
    const stop = watch.start();
    await vi.advanceTimersByTimeAsync(30 * 60_000);
    expect(fetch).toHaveBeenCalledTimes(1);

    page.set("hidden");
    await vi.advanceTimersByTimeAsync(4 * 60_000);
    page.set("visible");
    expect(fetch).toHaveBeenCalledTimes(1);

    page.set("hidden");
    await vi.advanceTimersByTimeAsync(5 * 60_000);
    page.set("visible");
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch).toHaveBeenCalledTimes(2);
    stop();
  });
});
