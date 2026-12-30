import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { syncLocation } from "../../src/desktop/deeplink.ts";
import { type LauncherApp, launcherApps } from "../../src/launcher/apps.ts";
import { DynamicApps } from "../../src/launcher/dynamic.ts";
import LauncherHost from "./LauncherHost.svelte";
import { layerHook } from "../../../packages/ui/src/layer-hook.ts";
import "@stube/tokens/tokens.css";
import { filesFixture, manifestFixture, shellFixture } from "../fixtures.ts";

const done: (() => unknown)[] = [];
let start = "";
beforeEach(() => {
  start = location.href;
  history.replaceState(null, "");
});
afterEach(async () => {
  for (const undo of done.splice(0).reverse()) await undo();
  document.body.replaceChildren();
  await settled();
  history.replaceState(null, "", start);
});

const settled = () => new Promise((resolve) => setTimeout(resolve, 100));

function phone(fullscreen = false) {
  const modules = ["Files", "Photos"].map((name) => {
    const module = filesFixture();
    const nav = { name, icon: "folder" };
    return {
      ...module,
      id: name.toLowerCase(),
      surface: { ...module.surface, nav },
    };
  });
  const { shell } = shellFixture(
    () => Promise.resolve(Response.json({ items: [] })),
    { manifest: { ...manifestFixture, modules } },
  );
  const discovery = new DynamicApps(shell, modules);
  const onhome = vi.fn();
  done.push(
    syncLocation(shell.windows, window, { compact: () => true, onhome }),
  );
  const view = mount(LauncherHost, {
    target: document.body,
    props: {
      shell,
      fullscreen,
      apps: launcherApps({ ...manifestFixture, modules }),
      discovery,
      onopen: (app: LauncherApp) => {
        if (app.module) shell.windows.open(app.module);
      },
    },
  });
  done.push(() => unmount(view));
  done.push(() => {
    discovery.dispose();
  });
  flushSync();
  const reopen = () =>
    userEvent.click(page.getByRole("button", { name: "Open launcher" }));
  return { windows: shell.windows, shell, onhome, reopen };
}

const choose = async (name: string) => {
  await userEvent.keyboard(name);
  await userEvent.keyboard("{Enter}");
  await settled();
};

describe("Back on a phone", () => {
  it("the_full_page_launcher_has_a_close_button", async () => {
    phone(true);
    await settled();
    await userEvent.click(page.getByRole("button", { name: "Close" }));
    await settled();
    expect(document.querySelector("dialog")?.open).toBe(false);
  });

  it("closing_the_launcher_is_not_a_step_home", async () => {
    const { onhome } = phone();
    await settled();
    await userEvent.keyboard("{Escape}");
    await settled();
    expect(onhome).not.toHaveBeenCalled();
    expect(document.querySelector("dialog")?.open).toBe(false);
  });

  it("an_app_chosen_in_the_launcher_is_one_back_from_the_app_before", async () => {
    const { windows, reopen } = phone();
    await settled();
    await choose("files");
    await reopen();
    await settled();
    await choose("photos");
    expect(windows.focusedEntry()?.route).toBe("/photos");
    history.back();
    await settled();
    expect(windows.focusedEntry()?.route).toBe("/files");
    expect(location.pathname).toBe("/app/files");
  });

  it("a_viewer_that_is_a_route_closes_with_one_step", async () => {
    const { windows, shell, reopen } = phone();
    await settled();
    await userEvent.keyboard("{Escape}");
    await settled();
    await reopen();
    await settled();
    await choose("files");
    const id = windows.focusedEntry()?.id ?? "";
    const context = shell.context(id, new AbortController().signal);
    context.navigate("/folder/a");
    context.navigate("/file/b");
    // A viewer for the file: a layer over its route, closed by going to the folder.
    layerHook.open?.(() => true)();
    context.navigate("/folder/a", { replace: true });
    await settled();
    expect(windows.focusedEntry()?.route).toBe("/files/folder/a");
    expect(location.pathname).toBe("/app/files/folder/a");
    history.back();
    await settled();
    expect(windows.focusedEntry()?.route).toBe("/files");
  });

  it("forward_returns_to_an_app_chosen_in_the_launcher", async () => {
    const { windows, reopen } = phone();
    await settled();
    await userEvent.keyboard("{Escape}");
    await settled();
    await reopen();
    await settled();
    await choose("files");
    await reopen();
    await settled();
    await choose("photos");
    history.back();
    await settled();
    expect(windows.focusedEntry()?.route).toBe("/files");
    history.forward();
    await settled();
    expect(windows.focusedEntry()?.route).toBe("/photos");
    expect(location.pathname).toBe("/app/photos");
  });

  it("back_from_the_launcher_stays_in_the_app", async () => {
    const { windows, reopen } = phone();
    await settled();
    await choose("files");
    await reopen();
    await settled();
    history.back();
    await settled();
    expect(document.querySelector("dialog")?.open).toBe(false);
    expect(windows.focusedEntry()?.route).toBe("/files");
    expect(location.pathname).toBe("/app/files");
  });
});
