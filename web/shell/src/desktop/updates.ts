/**
 * Update detection (design D10): the manifest is fetched again with `If-None-Match` every 30
 * minutes, when the page becomes visible after 5 minutes hidden, and when the event stream
 * reconnects (group 22 calls `check`). A new build shows a notice with a Reload action and never
 * reloads by itself; windows of a module that left the manifest are marked turned off.
 */
import { texts } from "../texts/index.ts";
import { ProblemError, type Unsubscribe } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import type { Manifest } from "../boot/types.ts";
import type { Toasts } from "../context/toasts.ts";
import type { Windows } from "../context/windows.ts";

export const CHECK_EVERY_MS = 30 * 60_000;
export const HIDDEN_FOR_MS = 5 * 60_000;

export interface ManifestWatchOptions {
  readonly fetch: (input: string, init?: RequestInit) => Promise<Response>;
  /** The manifest the page booted with. */
  readonly manifest: Manifest;
  readonly windows: Windows;
  readonly toasts: Toasts;
  readonly reload: () => void;
  readonly document: {
    readonly visibilityState: DocumentVisibilityState;
    addEventListener(type: "visibilitychange", cb: () => void): void;
    removeEventListener(type: "visibilitychange", cb: () => void): void;
  };
}

export class ManifestWatch {
  readonly #options: ManifestWatchOptions;
  #etag: string | null = null;
  /** The build the notice was last shown for; a newer one shows it again once it is dismissed. */
  #announced: string;
  #notice: number | null = null;

  constructor(options: ManifestWatchOptions) {
    this.#options = options;
    this.#announced = options.manifest.build;
  }

  /** Starts the timer and the visibility check; returns a function that stops them. */
  start(): Unsubscribe {
    const { document } = this.#options;
    const timer = setInterval(() => void this.check(), CHECK_EVERY_MS);
    let hiddenAt = document.visibilityState === "hidden" ? Date.now() : null;
    const changed = (): void => {
      if (document.visibilityState === "hidden") {
        hiddenAt = Date.now();
      } else if (hiddenAt !== null) {
        if (Date.now() - hiddenAt >= HIDDEN_FOR_MS) void this.check();
        hiddenAt = null;
      }
    };
    document.addEventListener("visibilitychange", changed);
    return () => {
      clearInterval(timer);
      document.removeEventListener("visibilitychange", changed);
    };
  }

  /** Fetches the manifest and acts on what changed; failures wait for the next check. */
  async check(): Promise<void> {
    const { fetch, manifest, windows, toasts, reload } = this.#options;
    try {
      const { data: latest, response } = await createApiClient<paths>({
        fetch,
      }).GET("/api/v1/ui/manifest", {
        init: { headers: this.#etag ? { "If-None-Match": this.#etag } : {} },
      });
      this.#etag = response.headers.get("etag");
      const enabled = new Set(latest.modules.map((m) => m.id));
      for (const module of manifest.modules)
        if (!enabled.has(module.id)) windows.turnOff(module.id);
      const showing = toasts.list.some((t) => t.id === this.#notice);
      if (latest.build !== this.#announced && !showing) {
        this.#announced = latest.build;
        this.#notice = toasts.show(texts().desktop.updated, {
          action: { label: texts().desktop.reload, run: reload },
        });
      }
    } catch (error) {
      // Refused, or the manifest is the same (304).
      if (error instanceof ProblemError) return;
      console.error(error);
    }
  }
}
