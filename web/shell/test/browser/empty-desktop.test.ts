import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { userEvent } from "vitest/browser";
import Desktop from "../../src/desktop/Desktop.svelte";
import EmptyDesktop from "../../src/desktop/EmptyDesktop.svelte";
import { type LauncherApp, launcherApps } from "../../src/launcher/apps.ts";
import { filesFixture, manifestFixture, windowsFixture } from "../fixtures.ts";

const views: ReturnType<typeof mount>[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  document.body.replaceChildren();
});

function show(apps: LauncherApp[]) {
  const onlauncher = vi.fn();
  const onopen = vi.fn();
  views.push(
    mount(EmptyDesktop, {
      target: document.body,
      props: { apps, onlauncher, onopen },
    }),
  );
  flushSync();
  return { onlauncher, onopen };
}

const heading = () => document.querySelector("h2")?.textContent;
const button = (name: string): HTMLButtonElement => {
  const found = [...document.querySelectorAll("button")].find(
    (b) => b.textContent.trim() === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
};

const withModules = () => launcherApps(manifestFixture);
const withoutModules = (systemApps = manifestFixture.system_apps) =>
  launcherApps({ ...manifestFixture, modules: [], system_apps: systemApps });

describe("empty desktop", () => {
  it("launcher_button_without_windows", async () => {
    const { onlauncher } = show(withModules());
    expect(heading()).toBe("No apps open");
    await userEvent.click(button("Open launcher"));
    expect(onlauncher).toHaveBeenCalledOnce();
  });

  it("hidden_while_a_window_is_open", () => {
    const windows = windowsFixture();
    views.push(
      mount(Desktop, {
        target: document.body,
        props: {
          windows,
          content: createRawSnippet(() => ({ render: () => "<p>App</p>" })),
          empty: createRawSnippet(() => ({
            render: () => '<p id="hint">Empty</p>',
          })),
        },
      }),
    );
    flushSync();
    expect(document.getElementById("hint")).not.toBeNull();
    windows.open(filesFixture());
    flushSync();
    expect(document.getElementById("hint")).toBeNull();
  });

  it("no_apps_offers_admin_to_admins", async () => {
    const { onopen } = show(withoutModules(["search", "settings", "admin"]));
    expect(heading()).toBe("No apps yet");
    await userEvent.click(button("Open Admin"));
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "system:admin" }),
    );
  });

  it("no_apps_asks_members_to_ask_an_admin", () => {
    show(withoutModules());
    expect(heading()).toBe("No apps yet");
    expect(document.body.textContent).toContain("Ask a household admin");
    expect(document.querySelector("button")).toBeNull();
  });
});
