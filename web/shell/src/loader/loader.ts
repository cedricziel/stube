/**
 * The module loader (design D3, D4): checks a bundle against the shell's contract, imports each
 * bundle once per page, and mounts windows into shadow roots with the bundle's stylesheets.
 */
import type { ModuleBundle, ModuleContext, MountHandle } from "@stube/sdk";
import type { ManifestModule } from "../boot/types.ts";
import { reflectTheme } from "../context/services.ts";

/** Why a module could not be loaded; shown in its window's error panel. */
export class LoadError extends Error {
  /** False when trying again cannot help (a contract or runtime mismatch). */
  readonly retryable: boolean;
  constructor(
    message: string,
    options?: ErrorOptions & { readonly retryable?: boolean },
  ) {
    super(message, options);
    this.name = "LoadError";
    this.retryable = options?.retryable ?? true;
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
  // Below 1.0.0 a minor is a breaking change (semver caret semantics).
  if (major === 0 && minor !== wantMinor) return false;
  if (minor !== wantMinor) return (minor ?? 0) > (wantMinor ?? 0);
  return (patch ?? 0) >= (wantPatch ?? 0);
}

export interface LoaderOptions {
  /** The shell's web contract version. */
  readonly contract: string;
  /** The Svelte version this shell page runs. */
  readonly svelte: string;
  /** The shell's Svelte version according to the manifest; differs after a server update. */
  readonly manifestSvelte: string;
  readonly importModule?: (url: string) => Promise<unknown>;
  /**
   * The page's `<link rel=stylesheet>` and `<style>` elements, copied into every shadow root
   * before the bundle's stylesheets: they carry the `@stube/ui` component styles that shared
   * bundles render. Read at each mount, because chunks loaded later add their own; an open
   * window keeps the copies it got, so under `vite dev` a CSS edit shows after a remount.
   */
  readonly sharedStyles?: () => Iterable<HTMLLinkElement | HTMLStyleElement>;
}

const isBundle = (value: unknown): value is ModuleBundle =>
  typeof (value as Partial<ModuleBundle> | null)?.mount === "function";

/** The longest a mount waits for its stylesheets. */
const STYLES_WAIT = 5_000;

export class ModuleLoader {
  /** By entry URL, so a changed bundle in a refreshed manifest is imported anew. */
  readonly #imports = new Map<string, Promise<ModuleBundle>>();
  /** Failed imports by entry URL: the browser caches a failed module, so retries add a query. */
  readonly #failures = new Map<string, number>();
  readonly #options: LoaderOptions;

  constructor(options: LoaderOptions) {
    this.#options = options;
  }

  /** The bundle's exports; imported once per module, again only after a failed import. */
  load(module: ManifestModule): Promise<ModuleBundle> {
    const key = module.bundle?.entry ?? module.id;
    let loading = this.#imports.get(key);
    if (!loading) {
      loading = this.#import(module);
      this.#imports.set(key, loading);
      loading.catch(() => this.#imports.delete(key));
    }
    return loading;
  }

  async #import(module: ManifestModule): Promise<ModuleBundle> {
    const { bundle } = module;
    if (!bundle)
      throw new LoadError(
        `${module.id} has no web interface (${module.reason ?? "none"})`,
        { retryable: false },
      );
    const { contract, svelte, manifestSvelte } = this.#options;
    if (!satisfiesContract(bundle.contract, contract))
      throw new LoadError(
        `${module.id} needs web contract ${bundle.contract}, but this Stube implements ${contract}`,
        { retryable: false },
      );
    if (bundle.runtime === "shared" && manifestSvelte !== svelte)
      throw new LoadError(
        `${module.id} is built for Svelte ${manifestSvelte}, but this page runs Svelte ${svelte}; reload the page`,
        { retryable: false },
      );
    const importModule =
      this.#options.importModule ??
      ((url: string) => import(/* @vite-ignore */ url));
    const failures = this.#failures.get(bundle.entry) ?? 0;
    const url = failures
      ? `${bundle.entry}?retry=${String(failures)}`
      : bundle.entry;
    let exports: unknown;
    try {
      exports = await importModule(url);
    } catch (cause) {
      this.#failures.set(bundle.entry, failures + 1);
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
    const link = (href: string, media = ""): HTMLLinkElement =>
      Object.assign(document.createElement("link"), {
        rel: "stylesheet",
        href,
        media,
      });
    const styles = [
      ...[...(this.#options.sharedStyles?.() ?? [])].flatMap((style) =>
        style instanceof HTMLLinkElement
          ? style.disabled
            ? []
            : [link(style.href, style.media)]
          : [style.cloneNode(true) as HTMLStyleElement],
      ),
      ...(module.bundle?.css ?? []).map((href) => link(href)),
    ];
    const container = document.createElement("div");
    container.className = "module";
    // Selectors cannot see the page's attributes from inside a shadow root, so motion is
    // repeated here, and contrast for what a module puts on a ground of its own with
    // `data-theme`. Theme and contrast reach the rest as inherited token values; a
    // `data-theme` here would let the copied token sheet override the contrast set.
    const unreflect = reflectTheme(ctx.theme, container, [
      "contrast",
      "motion",
    ]);
    // The window may have closed while the bundle loaded.
    if (ctx.signal.aborted) unreflect();
    else ctx.signal.addEventListener("abort", unreflect, { once: true });
    // Styles first, so the module's first layout and measurements see them.
    const styled = styles
      .filter((style) => style instanceof HTMLLinkElement)
      .map(
        (link) =>
          new Promise((resolve) => {
            link.addEventListener("load", resolve, { once: true });
            link.addEventListener("error", resolve, { once: true });
          }),
      );
    root.replaceChildren(...styles, container);
    // A browser can leave a sheet without either event; the app is better shown than never.
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([
      Promise.all(styled),
      new Promise((resolve) => {
        timer = setTimeout(resolve, STYLES_WAIT);
      }),
    ]);
    clearTimeout(timer);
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
