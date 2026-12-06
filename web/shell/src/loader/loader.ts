/**
 * The module loader (design D3, D4): checks a bundle against the shell's contract, imports each
 * bundle once per page, and mounts windows into shadow roots with the bundle's stylesheets.
 */
import type { ModuleBundle, ModuleContext, MountHandle } from "@stube/sdk";
import type { ManifestModule } from "../boot/types.ts";

/** Why a module could not be loaded; shown in its window's error panel. */
export class LoadError extends Error {
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "LoadError";
  }
}

/** Whether `version` satisfies a caret range such as `^1` or `^1.2`. */
export function satisfiesContract(range: string, version: string): boolean {
  const want = /^\^(\d+)(?:\.(\d+))?(?:\.(\d+))?$/.exec(range);
  const have = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!want || !have) return false;
  // Optional groups that did not match are undefined at runtime.
  const parts = (match: RegExpExecArray): number[] =>
    (match.slice(1) as (string | undefined)[]).map((p) => Number(p ?? 0));
  const [wantMajor, wantMinor, wantPatch] = parts(want);
  const [major, minor, patch] = parts(have);
  if (major !== wantMajor) return false;
  if (minor !== wantMinor) return (minor ?? 0) > (wantMinor ?? 0);
  return (patch ?? 0) >= (wantPatch ?? 0);
}

export interface LoaderOptions {
  /** The shell's web contract version. */
  readonly contract: string;
  readonly importModule?: (url: string) => Promise<unknown>;
  /**
   * Stylesheets every shadow root gets before the bundle's own: the shell's, which carry the
   * `@stube/ui` component styles that shared bundles render.
   */
  readonly sharedCss?: readonly string[];
}

const isBundle = (value: unknown): value is ModuleBundle =>
  typeof (value as Partial<ModuleBundle> | null)?.mount === "function";

export class ModuleLoader {
  readonly #imports = new Map<string, Promise<ModuleBundle>>();
  readonly #options: LoaderOptions;

  constructor(options: LoaderOptions) {
    this.#options = options;
  }

  /** The bundle's exports; imported once per module, again only after a failed import. */
  load(module: ManifestModule): Promise<ModuleBundle> {
    let loading = this.#imports.get(module.id);
    if (!loading) {
      loading = this.#import(module);
      this.#imports.set(module.id, loading);
      loading.catch(() => this.#imports.delete(module.id));
    }
    return loading;
  }

  async #import(module: ManifestModule): Promise<ModuleBundle> {
    const { bundle } = module;
    if (!bundle)
      throw new LoadError(
        `${module.id} has no web interface (${module.reason ?? "none"})`,
      );
    const contract = this.#options.contract;
    if (!satisfiesContract(bundle.contract, contract))
      throw new LoadError(
        `${module.id} needs web contract ${bundle.contract}, but this Stube implements ${contract}`,
      );
    const importModule =
      this.#options.importModule ??
      ((url: string) => import(/* @vite-ignore */ url));
    let exports: unknown;
    try {
      exports = await importModule(bundle.entry);
    } catch (cause) {
      throw new LoadError(`${module.id} could not be loaded`, { cause });
    }
    if (!isBundle(exports))
      throw new LoadError(`${module.id} exports no mount function`);
    return exports;
  }

  /**
   * Mounts a window of `module` into `host`'s shadow root: shared and bundle stylesheets, then a
   * container for `mount`. Reuses the shadow root on retry.
   */
  async mount(
    host: HTMLElement,
    module: ManifestModule,
    ctx: ModuleContext,
  ): Promise<MountHandle> {
    const bundle = await this.load(module);
    const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
    const links = [
      ...(this.#options.sharedCss ?? []),
      ...(module.bundle?.css ?? []),
    ].map((href) =>
      Object.assign(document.createElement("link"), {
        rel: "stylesheet",
        href,
      }),
    );
    const container = document.createElement("div");
    container.className = "module";
    root.replaceChildren(...links, container);
    return bundle.mount(container, ctx);
  }
}

/** Runs `unmount` with a time limit; false when it threw or did not finish in time. */
export async function unmountWithin(
  handle: MountHandle,
  ms: number,
): Promise<boolean> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<false>((resolve) => {
    timer = setTimeout(() => {
      resolve(false);
    }, ms);
  });
  try {
    return await Promise.race([
      Promise.resolve(handle.unmount()).then(() => true),
      timeout,
    ]);
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}
