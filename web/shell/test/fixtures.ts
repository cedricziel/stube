import { vi } from "vitest";
import type {
  BundleInfo,
  Manifest,
  ManifestModule,
  Session,
} from "../src/boot/types.ts";
import { shellTheme } from "../src/context/services.ts";
import { createShell, type ShellEnv } from "../src/context/shell.ts";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";
import type { WindowLayoutStorage } from "../src/desktop/persist.ts";

export const sessionFixture: Session = {
  account_id: "stube:core:account:0190aa00-0000-7000-8000-000000000001",
  household_id: "stube:core:household:0190aa00-0000-7000-8000-000000000002",
  display_name: "Ada",
  language: null,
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
export function filesFixture(): ManifestModule & { bundle: BundleInfo } {
  const [files] = manifestFixture.modules;
  if (!files?.bundle) throw new Error("fixture has no bundled module");
  return { ...files, bundle: files.bundle };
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

/** A fake `matchMedia` where exactly the `matching` queries match. */
export function media(matching: string[]) {
  return (query: string) => ({
    matches: matching.includes(query),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  });
}

/** A shell over `fetch` with the fixture session and manifest, on a 1280×800 desktop. */
class TestStorage implements WindowLayoutStorage {
  readonly #items = new Map<string, string>();

  get length(): number {
    return this.#items.size;
  }

  getItem(key: string): string | null {
    return this.#items.get(key) ?? null;
  }

  key(index: number): string | null {
    return [...this.#items.keys()][index] ?? null;
  }

  removeItem(key: string): void {
    this.#items.delete(key);
  }

  setItem(key: string, value: string): void {
    this.#items.set(key, value);
  }
}

export function shellFixture(
  fetch: ShellEnv["fetch"],
  {
    popup = true,
    compact = false,
    windowStorage = new TestStorage(),
    manifest = manifestFixture,
    session = sessionFixture,
  }: {
    popup?: boolean;
    compact?: boolean;
    windowStorage?: WindowLayoutStorage;
    manifest?: Manifest;
    session?: Session;
  } = {},
) {
  const channels: { name: string; listeners: ((e: MessageEvent) => void)[] }[] =
    [];
  const opened = { closed: false };
  const focus = new Set<() => void>();
  let windowCount = 0;
  const env: ShellEnv = {
    origin: "https://stube.test",
    fetch,
    windowStorage,
    compact,
    theme: shellTheme(media([])),
    openPopup: () => (popup ? opened : null),
    onFocus: (cb) => {
      focus.add(cb);
      return () => focus.delete(cb);
    },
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
    newId: () => `w_${String(++windowCount)}`,
    newKey: () => "key",
    area: { width: 1280, height: 800 },
    locale: "de-DE",
    timeZone: "Europe/Berlin",
    document: new EventTarget() as unknown as ShellEnv["document"],
  };
  const shell = createShell({ session, manifest }, env);
  return {
    shell,
    channels,
    /** The sign-in popup, and what runs when the person comes back. */
    opened,
    focus,
    assign: env.assign,
    theme: env.theme.state,
    windowStorage,
  };
}
