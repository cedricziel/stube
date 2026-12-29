import { describe, expect, it } from "vitest";
import type { Manifest } from "../src/boot/types.ts";
import { filterApps, launcherApps } from "../src/launcher/apps.ts";
import { filesFixture, manifestFixture } from "./fixtures.ts";

const files = filesFixture();
const manifest: Manifest = {
  ...manifestFixture,
  modules: [
    files,
    {
      ...files,
      id: "photos",
      surface: { ...files.surface, nav: { name: "Photos", icon: "photos" } },
    },
    {
      ...files,
      id: "phonebook",
      surface: { ...files.surface, nav: { name: "Phonebook", icon: "user" } },
    },
    {
      ...files,
      id: "music",
      surface: { ...files.surface, nav: { name: "Music", icon: "music" } },
      bundle: null,
    },
    { ...files, id: "sync", surface: { ...files.surface, nav: null } },
  ],
  system_apps: ["search", "settings", "admin"],
};
const names = (query: string, m = manifest) =>
  filterApps(launcherApps(m), query).map((app) => app.name);

describe("launcher apps", () => {
  it("lists_bundled_apps_with_nav_entries_then_system_apps", () => {
    expect(names("")).toEqual([
      "Files",
      "Photos",
      "Phonebook",
      "Settings",
      "Admin",
    ]);
    expect(manifest.modules.map((module) => module.id)).toContain("music");
  });

  // The launcher's field is the search; there is no app of that name to open.
  it("offers_no_search_app", () => {
    expect(names("search")).toEqual([]);
  });

  it("filters_apps_by_substring", () => {
    expect(names("pho")).toEqual(["Photos", "Phonebook"]);
    expect(names("OTO")).toEqual(["Photos"]);
    // Prefix matches come before matches inside the name.
    expect(names("s")).toEqual(["Settings", "Files", "Photos"]);
    expect(names("zzz")).toEqual([]);
  });

  it("admin_hidden_for_member_manifest", () => {
    expect(
      names("", { ...manifest, system_apps: ["search", "settings"] }),
    ).not.toContain("Admin");
  });
});
