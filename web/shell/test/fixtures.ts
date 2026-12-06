import type { Manifest, ManifestModule, Session } from "../src/boot/types.ts";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";

export const sessionFixture: Session = {
  account_id: "stube:core:account:0190aa00-0000-7000-8000-000000000001",
  household_id: "stube:core:household:0190aa00-0000-7000-8000-000000000002",
  display_name: "Ada",
  role: "owner",
  scopes: ["core:read", "core:write", "files:read", "files:write"],
  csrf_token: "csrf-token",
  admin: null,
  idle_expires_at: "2027-01-01T00:00:00Z",
};

export const manifestFixture: Manifest = {
  build: "b3:test",
  contract: "1.0.0",
  runtime: { svelte: "5.60.2" },
  import_map: { imports: {} },
  household: { id: sessionFixture.household_id, name: "Ziel" },
  modules: [
    {
      id: "files",
      version: "0.1.0",
      authorized: true,
      surface: {
        nav: { name: "Files", icon: "files" },
        routes: ["/files/folder/{id}", "/files/file/{id}"],
        open_with: [{ mime: "*/*", route: "/files/file/{id}" }],
        share_targets: [],
      },
      bundle: {
        entry: "/ui/modules/files/index-3f9a.js",
        css: ["/ui/modules/files/index-77c1.css"],
        contract: "^1",
        runtime: "shared",
        windows: {
          multi: true,
          default_size: [880, 600],
          min_size: [360, 280],
        },
        backgrounds: [],
        accepts: ["files/file", "files/folder"],
      },
      content_reads: [],
    },
  ],
  system_apps: ["search", "settings"],
  features: { notifications: true, web_push: true, semantic_search: false },
};

/** The fixture's Files module. */
export function filesFixture(): ManifestModule {
  const [files] = manifestFixture.modules;
  if (!files) throw new Error("fixture has no module");
  return files;
}

/** Windows on a 1280×800 desktop with ids `w_1`, `w_2`, … */
export function windowsFixture(): Windows {
  let n = 0;
  return new Windows({
    area: { width: 1280, height: 800 },
    newId: () => `w_${String(++n)}`,
    toasts: new Toasts(),
  });
}
