import { describe, expect, it } from "vitest";
import type { ManifestModule } from "../src/boot/types.ts";
import type { Windows } from "../src/context/windows.ts";
import { defaultPinned, dockItems } from "../src/dock/dock.ts";
import { filesFixture, windowsFixture } from "./fixtures.ts";

const files = filesFixture();
const notes: ManifestModule = {
  ...files,
  id: "notes",
  surface: { ...files.surface, nav: { name: "Notes", icon: "files" } },
};
const music: ManifestModule = {
  ...files,
  id: "music",
  surface: { ...files.surface, nav: { name: "Music", icon: "music" } },
  bundle: null,
};
const hidden: ManifestModule = {
  ...files,
  id: "sync",
  surface: { ...files.surface, nav: null },
};
const modules = [files, notes, music, hidden];

const ids = (w: Windows, pinned: readonly string[]) =>
  dockItems(modules, pinned, w).map((item) => [
    item.module.id,
    pinned.includes(item.module.id),
    item.windows.length,
  ]);

describe("dock", () => {
  it("pins_enabled_apps_with_nav_entries_by_default", () => {
    expect(defaultPinned(modules)).toEqual(["files", "notes"]);
  });

  it("does_not_show_modules_without_a_web_bundle", () => {
    expect(
      dockItems(modules, ["files", "music"], windowsFixture()).map(
        ({ module }) => module.id,
      ),
    ).toEqual(["files"]);
  });

  it("running_unpinned_app_appears_until_closed", async () => {
    const w = windowsFixture();
    expect(ids(w, ["files"])).toEqual([["files", true, 0]]);
    const id = w.open(notes) ?? "";
    expect(ids(w, ["files"])).toEqual([
      ["files", true, 0],
      ["notes", false, 1],
    ]);
    await w.close(id);
    expect(ids(w, ["files"])).toEqual([["files", true, 0]]);
  });

  it("badge_sums_per_app", () => {
    const w = windowsFixture();
    const a = w.open(files) ?? "";
    const b = w.open(files, { newWindow: true }) ?? "";
    const c = w.open(notes) ?? "";
    const badges = () =>
      dockItems(modules, ["files", "notes"], w).map((item) => item.badge);
    expect(badges()).toEqual([null, null]);
    w.setBadge(a, 3);
    w.setBadge(b, 2);
    w.setBadge(c, 0);
    expect(badges()).toEqual([5, null]);
    // Only positive whole numbers count; anything else clears the window's badge.
    w.setBadge(b, -5);
    w.setBadge(c, Number.NaN);
    expect(badges()).toEqual([3, null]);
    w.setBadge(c, 2.7);
    expect(badges()).toEqual([3, 2]);
  });

  it("lists_windows_most_recently_used_first", () => {
    const w = windowsFixture();
    const a = w.open(files) ?? "";
    const b = w.open(files, { newWindow: true }) ?? "";
    w.focus(a);
    expect(dockItems(modules, [], w)[0]?.windows.map((e) => e.id)).toEqual([
      a,
      b,
    ]);
  });
});
