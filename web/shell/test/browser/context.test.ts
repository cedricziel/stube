import type { ModuleContext } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ManifestModule } from "../../src/boot/types.ts";
import {
  createModuleContext,
  type ModuleServices,
} from "../../src/context/context.ts";
import { Toasts } from "../../src/context/toasts.ts";
import { Windows } from "../../src/context/windows.ts";
import { ModuleLoader } from "../../src/loader/loader.ts";
import ModuleView from "../../src/loader/ModuleView.svelte";

const urls: string[] = [];
afterEach(() => {
  for (const url of urls.splice(0)) URL.revokeObjectURL(url);
  document.body.replaceChildren();
  delete (globalThis as { __seen?: unknown }).__seen;
});

// The module records whether its signal was already aborted while `unmount` ran.
const ENTRY = `
export function mount(el, ctx) {
  globalThis.__seen = { ctx, abortedDuringUnmount: null };
  return { unmount() { globalThis.__seen.abortedDuringUnmount = ctx.signal.aborted; } };
}`;

const notes: ManifestModule = {
  id: "notes",
  version: "0.1.0",
  authorized: true,
  surface: { nav: null, routes: [], open_with: [], share_targets: [] },
  bundle: {
    entry: "",
    css: [],
    contract: "^1",
    runtime: "bundled",
    windows: { multi: false },
    backgrounds: [],
    accepts: [],
  },
  content_reads: [],
};

describe("window context", () => {
  it("signal_aborts_after_unmount", async () => {
    const entry = URL.createObjectURL(
      new Blob([ENTRY], { type: "text/javascript" }),
    );
    urls.push(entry);
    const module = {
      ...notes,
      bundle: notes.bundle ? { ...notes.bundle, entry } : null,
    };
    const windows = new Windows({
      area: { width: 1200, height: 800 },
      newId: () => "w_1",
      toasts: new Toasts(),
    });
    const id = windows.open(module) ?? "";
    const target = document.createElement("div");
    document.body.append(target);
    const view = mount(ModuleView, {
      target,
      props: {
        module,
        loader: new ModuleLoader({
          contract: "1.0.0",
          svelte: "5",
          manifestSvelte: "5",
        }),
        context: (signal: AbortSignal) =>
          createModuleContext({
            windows,
            windowId: id,
            services: { theme: createTestContext().theme } as ModuleServices,
            signal,
          }),
        onclose: vi.fn(),
        words: { failed: "", unfit: "", tryAgain: "" },
      },
    });
    flushSync();
    const seen = () =>
      (
        globalThis as {
          __seen?: {
            ctx: ModuleContext;
            abortedDuringUnmount: boolean | null;
          };
        }
      ).__seen;
    await vi.waitFor(() => {
      expect(seen()).toBeDefined();
    });
    const onRoute = vi.fn();
    seen()?.ctx.onRouteChange(onRoute);
    expect(seen()?.ctx.signal.aborted).toBe(false);

    await unmount(view);
    await vi.waitFor(() => {
      expect(seen()?.ctx.signal.aborted).toBe(true);
    });
    expect(seen()?.abortedDuringUnmount).toBe(false);
    windows.navigate(id, "/later");
    expect(onRoute).not.toHaveBeenCalled();
  });
});
