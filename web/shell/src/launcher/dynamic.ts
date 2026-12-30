/**
 * Session-only launcher entries declared by an authorized module's `dynamic_apps` surface.
 * Responses are validated against that module's global app IDs and built-in icons; the entries
 * never touch browser storage and are cleared on a session change or a failed refresh.
 */
import { fillRoute, isGlobalId } from "@stube/sdk";
import { ICON_NAMES, type IconName } from "@stube/tokens/icons";
import { createSubscriber } from "svelte/reactivity";
import type { ManifestModule } from "../boot/types.ts";
import type { LauncherApp } from "./apps.ts";

export interface DynamicSession {
  readonly api: {
    fetch(path: string, init?: RequestInit): Promise<Response>;
  };
  onSessionChange?: ((cb: () => void) => () => void) | undefined;
}

const NAME = /^[^\p{Cc}]{1,80}$/u;
const FALLBACK_ICON: IconName = "grid";
const APPS_CHANGED = "stube:dynamic-apps-changed";

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

export function dynamicProviders(
  modules: readonly ManifestModule[],
): ManifestModule[] {
  return modules.filter(
    (module) =>
      module.authorized &&
      module.bundle &&
      module.surface.dynamic_apps === true,
  );
}

function entriesFor(
  module: ManifestModule,
  body: unknown,
): LauncherApp[] | null {
  if (!isObject(body) || !Array.isArray(body["items"])) return null;
  const prefix = `stube:${module.id}:app:`;
  const seen = new Set<string>();
  const apps: LauncherApp[] = [];
  for (const raw of body["items"]) {
    if (!isObject(raw)) continue;
    const id = raw["id"];
    const name = raw["name"];
    const icon = raw["icon"];
    if (
      typeof id !== "string" ||
      typeof name !== "string" ||
      typeof icon !== "string" ||
      !id.startsWith(prefix) ||
      !isGlobalId(id) ||
      !NAME.test(name) ||
      name.trim() !== name ||
      seen.has(id)
    )
      continue;
    seen.add(id);
    apps.push({
      id,
      name,
      icon: ICON_NAMES.find((known) => known === icon) ?? FALLBACK_ICON,
      module,
      route: fillRoute("/app/{id}", { id }),
    });
  }
  return apps;
}

export class DynamicApps {
  readonly #providers: readonly ManifestModule[];
  readonly #session: DynamicSession;
  readonly #entries = new Map<string, LauncherApp[]>();
  readonly #controllers = new Map<string, AbortController>();
  readonly #listeners = new Set<() => void>();
  readonly #track = createSubscriber((update) => {
    this.#listeners.add(update);
    return () => this.#listeners.delete(update);
  });
  readonly #offSession: () => void;
  readonly #onVisible = (): void => {
    if (document.visibilityState === "visible") this.refresh();
  };
  readonly #onAppsChanged = (): void => {
    this.refresh();
  };
  #disposed = false;

  constructor(session: DynamicSession, modules: readonly ManifestModule[]) {
    this.#session = session;
    this.#providers = dynamicProviders(modules);
    this.#offSession =
      session.onSessionChange?.(() => {
        this.dispose();
      }) ?? (() => undefined);
    if (typeof document !== "undefined")
      document.addEventListener("visibilitychange", this.#onVisible);
    if (typeof window !== "undefined")
      window.addEventListener(APPS_CHANGED, this.#onAppsChanged);
  }

  /** The entries of every provider, in manifest order. */
  get apps(): LauncherApp[] {
    this.#track();
    return this.#providers.flatMap(
      (provider) => this.#entries.get(provider.id) ?? [],
    );
  }

  /** Asks every provider again, dropping old entries until each answer is checked. */
  refresh(): void {
    if (this.#disposed) return;
    for (const provider of this.#providers) void this.#load(provider);
  }

  /** Stops discovery and drops every entry; later refreshes do nothing. */
  dispose(): void {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#offSession();
    if (typeof document !== "undefined")
      document.removeEventListener("visibilitychange", this.#onVisible);
    if (typeof window !== "undefined")
      window.removeEventListener(APPS_CHANGED, this.#onAppsChanged);
    for (const controller of this.#controllers.values()) controller.abort();
    this.#controllers.clear();
    if (this.#entries.size === 0) return;
    this.#entries.clear();
    this.#emit();
  }

  async #load(module: ManifestModule): Promise<void> {
    this.#controllers.get(module.id)?.abort();
    const controller = new AbortController();
    this.#controllers.set(module.id, controller);
    this.#keep(module.id, []);
    const current = (): boolean => !controller.signal.aborted;
    try {
      const response = await this.#session.api.fetch(
        `/api/${encodeURIComponent(module.id)}/v1/apps`,
        {
          headers: { accept: "application/json" },
          signal: controller.signal,
        },
      );
      if (!current() || !response.ok) return;
      const body: unknown = await response.json().catch(() => null);
      if (!current() || body === null) return;
      const apps = entriesFor(module, body);
      if (apps === null) return;
      this.#keep(module.id, apps);
    } catch {
      // A failed refresh leaves this provider's old entries cleared.
    } finally {
      if (this.#controllers.get(module.id) === controller)
        this.#controllers.delete(module.id);
    }
  }

  #keep(moduleId: string, apps: LauncherApp[]): void {
    if (this.#disposed) return;
    const before = this.#entries.get(moduleId);
    if (!before?.length && apps.length === 0) return;
    if (apps.length === 0) this.#entries.delete(moduleId);
    else this.#entries.set(moduleId, apps);
    this.#emit();
  }

  #emit(): void {
    for (const cb of this.#listeners) cb();
  }
}
