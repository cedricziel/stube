import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ModuleLoader } from "../../src/loader/loader.ts";
import ModuleView from "../../src/loader/ModuleView.svelte";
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
  extra: { css?: string; contract?: string } = {},
): ManifestModule => ({
  id,
  version: "0.1.0",
  authorized: true,
  surface: { nav: null, routes: [], open_with: [], share_targets: [] },
  bundle: {
    entry: blob(entryCode, "text/javascript"),
    css: extra.css ? [blob(extra.css, "text/css")] : [],
    contract: extra.contract ?? "^1",
    runtime: "bundled",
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
) {
  const target = document.createElement("div");
  document.body.append(target);
  let ctx: ModuleContext | undefined;
  const props = {
    module,
    loader,
    unmountTimeoutMs,
    context: (signal: AbortSignal): ModuleContext => {
      const test = createTestContext({ module });
      ctx = { ...test, signal, window: { ...test.window, id: windowId } };
      return ctx;
    },
    onclose: vi.fn(),
  };
  const view = mount(ModuleView, { target, props });
  views.push(view);
  flushSync();
  return { target, view, props, ctx: () => ctx };
}

const loaderWith = (
  importModule = (url: string) => import(/* @vite-ignore */ url),
) => new ModuleLoader({ contract: "1.0.0", importModule });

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
});
