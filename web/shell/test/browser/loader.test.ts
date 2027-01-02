import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type LoaderOptions, ModuleLoader } from "../../src/loader/loader.ts";
import ModuleView from "../../src/loader/ModuleView.svelte";
import tokens from "../../../packages/tokens/dist/tokens.css?url";
import type { ManifestModule } from "../../src/boot/types.ts";

const urls: string[] = [];
const blob = (code: string, type: string): string => {
  const url = URL.createObjectURL(new Blob([code], { type }));
  urls.push(url);
  return url;
};

const moduleWith = (
  id: string,
  entryCode: string,
  extra: { css?: string; contract?: string; shared?: boolean } = {},
): ManifestModule => ({
  id,
  version: "0.1.0",
  authorized: true,
  surface: { nav: null, routes: [], open_with: [], share_targets: [] },
  bundle: {
    entry: blob(entryCode, "text/javascript"),
    css: extra.css ? [blob(extra.css, "text/css")] : [],
    contract: extra.contract ?? "^1",
    runtime: extra.shared ? "shared" : "bundled",
    windows: { multi: true },
    backgrounds: [],
    accepts: [],
  },
  content_reads: [],
});

const RENDERS = `
export function mount(el, ctx) {
  globalThis.__mounts = (globalThis.__mounts ?? []).concat(ctx.window.id);
  el.innerHTML = '<button>In module</button>';
  return { unmount() { el.innerHTML = ''; } };
}`;

type View = ReturnType<typeof mount>;
const views: View[] = [];

function show(
  module: ManifestModule,
  loader: ModuleLoader,
  windowId = "w_1",
  unmountTimeoutMs = 5_000,
  mountTimeoutMs?: number,
  contrast: ModuleContext["theme"]["contrast"] = "normal",
) {
  const target = document.createElement("div");
  document.body.append(target);
  let ctx: ModuleContext | undefined;
  const props = {
    module,
    loader,
    unmountTimeoutMs,
    mountTimeoutMs,
    context: (signal: AbortSignal): ModuleContext => {
      const test = createTestContext({ module });
      ctx = {
        ...test,
        signal,
        theme: { ...test.theme, contrast },
        window: { ...test.window, id: windowId },
      };
      return ctx;
    },
    onclose: vi.fn(),
    words: {
      failed: "This app stopped working",
      unfit: "This app can't run in this version of Stube",
      tryAgain: "Try again",
      closeWindow: "Close window",
    },
  };
  const view = mount(ModuleView, { target, props });
  views.push(view);
  flushSync();
  return { target, view, props, ctx: () => ctx };
}

const loaderWith = (
  importModule = (url: string) => import(/* @vite-ignore */ url),
  svelte = { shell: "5.60.2", manifest: "5.60.2" },
  sharedStyles: NonNullable<LoaderOptions["sharedStyles"]> = () => [],
) =>
  new ModuleLoader({
    contract: "1.0.0",
    svelte: svelte.shell,
    manifestSvelte: svelte.manifest,
    importModule,
    sharedStyles,
  });

afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
  delete (globalThis as { __mounts?: unknown }).__mounts;
});

const moduleButton = (
  target: HTMLElement,
): HTMLButtonElement | null | undefined =>
  target.querySelector(".host")?.shadowRoot?.querySelector("button");

describe("module loader", () => {
  /** A browser can leave a copied stylesheet without ever reporting it loaded. */
  it("mounts_when_a_stylesheet_never_reports_it_loaded", async () => {
    const silent = vi
      .spyOn(HTMLLinkElement.prototype, "addEventListener")
      .mockImplementation(() => undefined);
    const { target } = show(
      moduleWith("files", RENDERS, { css: ".a{}" }),
      loaderWith(),
    );
    await vi.waitFor(
      () => {
        expect(moduleButton(target)).toBeTruthy();
      },
      { timeout: 8000 },
    );
    silent.mockRestore();
  });

  it("an_app_that_never_loads_is_said_to_have_failed_after_the_limit", async () => {
    const { target } = show(
      moduleWith("files", RENDERS),
      loaderWith(() => new Promise<never>(() => undefined)),
      "w_1",
      5_000,
      50,
    );
    await vi.waitFor(() => {
      expect(target.textContent).toContain("This app stopped working");
    });
  });

  it("imports_bundle_once_for_two_windows", async () => {
    const importModule = vi.fn((url: string) => import(/* @vite-ignore */ url));
    const loader = loaderWith(importModule);
    const files = moduleWith("files", RENDERS);
    const a = show(files, loader, "w_a");
    const b = show(files, loader, "w_b");
    await vi.waitFor(() => {
      expect(moduleButton(a.target)).toBeTruthy();
      expect(moduleButton(b.target)).toBeTruthy();
    });
    expect(importModule).toHaveBeenCalledTimes(1);
    expect((globalThis as { __mounts?: string[] }).__mounts).toEqual([
      "w_a",
      "w_b",
    ]);
  });

  it("mount_throw_shows_error_panel_only_in_its_window", async () => {
    const loader = loaderWith();
    const broken = show(
      moduleWith(
        "broken",
        "export function mount() { throw new Error('boom'); }",
      ),
      loader,
    );
    const fine = show(moduleWith("fine", RENDERS), loader);
    await vi.waitFor(() => {
      expect(broken.target.textContent).toContain("This app stopped working");
    });
    await vi.waitFor(() => {
      expect(moduleButton(fine.target)).toBeTruthy();
    });
    expect(fine.target.textContent).not.toContain("stopped working");
    const buttons = [...broken.target.querySelectorAll("button")].map((b) =>
      b.textContent.trim(),
    );
    expect(buttons).toEqual(["Try again", "Close window"]);
  });

  it("refuses_contract_mismatch", async () => {
    const importModule = vi.fn((url: string) => import(/* @vite-ignore */ url));
    const view = show(
      moduleWith("future", RENDERS, { contract: "^2" }),
      loaderWith(importModule),
    );
    await vi.waitFor(() => {
      expect(view.target.textContent).toContain("needs web contract ^2");
    });
    expect(view.target.textContent).toContain("1.0.0");
    expect(importModule).not.toHaveBeenCalled();
  });

  it("module_css_does_not_leak_into_dock", async () => {
    const dock = document.createElement("button");
    dock.textContent = "Dock";
    document.body.append(dock);
    const view = show(
      moduleWith("red", RENDERS, { css: "button { color: rgb(255, 0, 0); }" }),
      loaderWith(),
    );
    await vi.waitFor(() => {
      const button = moduleButton(view.target);
      expect(button && getComputedStyle(button).color).toBe("rgb(255, 0, 0)");
    });
    expect(getComputedStyle(dock).color).not.toBe("rgb(255, 0, 0)");
  });

  it("shared_link_and_style_elements_reach_the_shadow_root", async () => {
    const page: (HTMLLinkElement | HTMLStyleElement)[] = [];
    const view = show(
      moduleWith("files", RENDERS),
      loaderWith(undefined, undefined, () => page),
    );
    // The page's styles are read at mount, after the loader was created: `vite dev` injects
    // `<style>` elements as modules load, a build `<link>`s per chunk.
    const link = Object.assign(document.createElement("link"), {
      rel: "stylesheet",
      href: blob("button { color: rgb(0, 128, 0); }", "text/css"),
    });
    const style = document.createElement("style");
    style.textContent = "button { background-color: rgb(0, 0, 255); }";
    document.head.append(link, style);
    page.push(link, style);
    try {
      await vi.waitFor(() => {
        const button = moduleButton(view.target);
        expect(button && getComputedStyle(button).color).toBe("rgb(0, 128, 0)");
        expect(button && getComputedStyle(button).backgroundColor).toBe(
          "rgb(0, 0, 255)",
        );
      });
      // Copies, not the page's own elements.
      expect([link.parentNode, style.parentNode]).toEqual([
        document.head,
        document.head,
      ]);
    } finally {
      link.remove();
      style.remove();
    }
  });

  it("a_dark_part_of_a_module_has_more_contrast_when_the_page_has", async () => {
    const loader = loaderWith(undefined, undefined, () => [
      Object.assign(document.createElement("link"), {
        rel: "stylesheet",
        href: tokens,
      }),
    ]);
    const code = `export function mount(el, ctx) {
      el.innerHTML = '<p data-theme="dark" style="color: var(--ink-muted)">Words</p>';
      return { unmount() {} };
    }`;
    const colours: string[] = [];
    for (const contrast of ["normal", "more"] as const) {
      const view = show(
        moduleWith("dark", code),
        loader,
        "w_1",
        5_000,
        undefined,
        contrast,
      );
      const words = await vi.waitFor(() => {
        const found = view.target
          .querySelector(".host")
          ?.shadowRoot?.querySelector("p");
        if (!found) throw new Error("not mounted");
        return found;
      });
      colours.push(getComputedStyle(words).color);
    }
    expect(colours).toEqual(["rgb(184, 173, 160)", "rgb(242, 236, 228)"]);
  });

  it("slow_unmount_times_out", async () => {
    const view = show(
      moduleWith(
        "slow",
        `export function mount(el) { el.textContent = 'slow'; return { unmount: () => new Promise(() => {}) }; }`,
      ),
      loaderWith(),
      "w_1",
      50,
    );
    await vi.waitFor(() => {
      expect(view.ctx()).toBeDefined();
    });
    await vi.waitFor(() => {
      expect(view.target.querySelector(".host")?.shadowRoot?.textContent).toBe(
        "slow",
      );
    });
    const exported = view.view as { teardown(): Promise<boolean> };
    await expect(exported.teardown()).resolves.toBe(false);
    flushSync();
    expect(view.ctx()?.signal.aborted).toBe(true);
    expect(view.target.textContent).toContain("This app stopped working");
  });

  it("refuses_shared_bundle_for_other_svelte", async () => {
    const importModule = vi.fn((url: string) => import(/* @vite-ignore */ url));
    const view = show(
      moduleWith("files", RENDERS, { shared: true }),
      loaderWith(importModule, { shell: "5.60.2", manifest: "5.61.0" }),
    );
    await vi.waitFor(() => {
      expect(view.target.textContent).toContain("Svelte 5.61.0");
    });
    expect(view.target.textContent).not.toContain("Try again");
    expect(importModule).not.toHaveBeenCalled();
  });

  it("closing_while_mounting_still_unmounts", async () => {
    let finish: (value: unknown) => void = () => undefined;
    const unmounted = vi.fn();
    const importModule = vi.fn(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const view = show(moduleWith("late", RENDERS), loaderWith(importModule));
    await vi.waitFor(() => {
      expect(importModule).toHaveBeenCalled();
    });
    const exported = view.view as { teardown(): Promise<boolean> };
    await exported.teardown();
    finish({ mount: () => ({ unmount: unmounted }) });
    await vi.waitFor(() => {
      expect(unmounted).toHaveBeenCalledOnce();
    });
  });

  it("retry_after_failed_import_imports_again", async () => {
    const importModule = vi
      .fn<(url: string) => Promise<unknown>>()
      .mockRejectedValueOnce(new TypeError("network"))
      .mockImplementation(
        (url) => import(/* @vite-ignore */ url.split("?")[0] ?? url),
      );
    const view = show(moduleWith("flaky", RENDERS), loaderWith(importModule));
    await vi.waitFor(() => {
      expect(view.target.textContent).toContain("could not be loaded");
    });
    const retry = [...view.target.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Try again",
    );
    retry?.click();
    await vi.waitFor(() => {
      expect(moduleButton(view.target)).toBeTruthy();
    });
    expect(importModule.mock.calls[1]?.[0]).toMatch(/\?retry=1$/);
  });
});
