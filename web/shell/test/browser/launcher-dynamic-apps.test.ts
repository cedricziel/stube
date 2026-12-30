import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { ICON_NAMES } from "@stube/tokens/icons";
import type { Manifest } from "../../src/boot/types.ts";
import { launcherApps } from "../../src/launcher/apps.ts";
import { DynamicApps } from "../../src/launcher/dynamic.ts";
import LauncherHost from "./LauncherHost.svelte";
import "@stube/tokens/tokens.css";
import { filesFixture, manifestFixture, shellFixture } from "../fixtures.ts";

const views: ReturnType<typeof mount>[] = [];
const stops: (() => void)[] = [];
afterEach(async () => {
  for (const view of views.splice(0)) await unmount(view);
  for (const stop of stops.splice(0)) stop();
  document.body.replaceChildren();
  localStorage.removeItem("stube.session-change");
});

type FetchHandler = (
  url: URL,
  init?: RequestInit,
) => Promise<Response> | undefined;

async function clearLauncher() {
  for (const view of views.splice(0)) await unmount(view);
  for (const stop of stops.splice(0)) stop();
  document.body.replaceChildren();
}

function showLauncher(
  manifest: Manifest,
  handler: FetchHandler = () => undefined,
) {
  const { shell } = shellFixture(
    (input, init) => {
      const url = new URL(input, "https://stube.test");
      return (
        handler(url, init) ??
        Promise.resolve(Response.json({ items: [], unread_count: 0 }))
      );
    },
    { manifest },
  );
  const discovery = new DynamicApps(shell, manifest.modules);
  stops.push(() => {
    discovery.dispose();
  });
  const onopen = vi.fn();
  views.push(
    mount(LauncherHost, {
      target: document.body,
      props: { shell, apps: launcherApps(manifest), discovery, onopen },
    }),
  );
  flushSync();
  return { shell, onopen };
}

function tablesModule({ dynamic = true, authorized = true } = {}) {
  const base = filesFixture();
  return {
    ...base,
    id: "tables",
    authorized,
    surface: {
      ...base.surface,
      nav: { name: "Tables", icon: "grid" },
      routes: [],
      open_with: [],
      share_targets: [],
      ...(dynamic ? { dynamic_apps: true } : {}),
    },
  };
}

const dynamicManifest = (module = tablesModule()): Manifest => ({
  ...manifestFixture,
  modules: [filesFixture(), module],
});

const uuid = (n: number) =>
  `0190aa00-0000-7000-8000-${String(n).padStart(12, "0")}`;

const appEntry = (n: number, name: string, icon = "grid") => ({
  id: `stube:tables:app:${uuid(n)}`,
  name,
  icon,
});

const option = (text: string) =>
  [...document.querySelectorAll<HTMLElement>("[role=option]")].find((row) =>
    row.textContent.includes(text),
  );

const problem = (status: number, type: string) =>
  Response.json(
    { type, title: "Unavailable", status },
    {
      status,
      headers: { "content-type": "application/problem+json" },
    },
  );

const microtasks = async (): Promise<void> => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
};

describe("launcher dynamic apps", () => {
  it("dynamic_apps_are_opt_in", async () => {
    const asked: string[] = [];
    const answer: FetchHandler = (url) => {
      if (url.pathname !== "/api/tables/v1/apps") return undefined;
      asked.push(url.pathname);
      return Promise.resolve(
        Response.json({ items: [appEntry(1, "Home Inventory")] }),
      );
    };

    showLauncher(dynamicManifest(), answer);
    await expect.poll(() => option("Home Inventory")).toBeTruthy();
    expect(option("Tables")).toBeTruthy();
    expect(asked).toEqual(["/api/tables/v1/apps"]);
    expect(option("Files")).toBeTruthy();

    await clearLauncher();
    showLauncher(dynamicManifest(tablesModule({ dynamic: false })), answer);
    await microtasks();
    expect(asked).toEqual(["/api/tables/v1/apps"]);
    expect(option("Home Inventory")).toBeUndefined();
    expect(option("Files")).toBeTruthy();
  });

  it("web_dynamic_apps_clear_on_switch_or_failure", async () => {
    let release!: (response: Response) => void;
    let apps = 0;
    let signal: AbortSignal | undefined;
    const { shell } = showLauncher(dynamicManifest(), (url, init) => {
      if (url.pathname === "/api/tables/v1/apps") {
        apps += 1;
        if (apps === 1) {
          signal = init?.signal ?? undefined;
          return new Promise<Response>((resolve) => {
            release = resolve;
          });
        }
        return Promise.resolve(Response.json({ items: [] }));
      }
      if (url.pathname === "/bff/household")
        return Promise.resolve(new Response(null, { status: 204 }));
      return undefined;
    });
    await expect.poll(() => apps).toBe(1);

    await shell.account.switchTo(
      "stube:core:household:0190aa00-0000-7000-8000-000000000099",
    );
    expect(signal?.aborted).toBe(true);
    release(Response.json({ items: [appEntry(1, "Home Inventory")] }));
    await microtasks();
    flushSync();

    expect(document.body.textContent).not.toContain("Home Inventory");
    expect(option("Files")).toBeTruthy();
  });

  it.each(["switchTo", "signOut"] as const)(
    "session_change_stops_visibility_refresh (%s)",
    async (action) => {
      let calls = 0;
      const { shell } = showLauncher(dynamicManifest(), (url) => {
        if (url.pathname === "/api/tables/v1/apps") {
          calls += 1;
          return Promise.resolve(
            Response.json({
              items: [appEntry(calls, `Visible ${String(calls)}`)],
            }),
          );
        }
        if (url.pathname === "/bff/household" || url.pathname === "/bff/logout")
          return Promise.resolve(new Response(null, { status: 204 }));
        return undefined;
      });
      await expect.poll(() => option("Visible 1")).toBeTruthy();
      expect(calls).toBe(1);

      if (action === "switchTo")
        await shell.account.switchTo(
          "stube:core:household:0190aa00-0000-7000-8000-000000000099",
        );
      else await shell.account.signOut();
      flushSync();

      expect(option("Visible 1")).toBeUndefined();
      document.dispatchEvent(new Event("visibilitychange"));
      flushSync();
      await microtasks();
      expect(calls).toBe(1);
      expect(document.body.textContent).not.toContain("Visible 1");
    },
  );

  it("visibility_refreshes_entries_without_keeping_old_ones", async () => {
    let calls = 0;
    let finish!: (response: Response) => void;
    showLauncher(dynamicManifest(), (url) => {
      if (url.pathname !== "/api/tables/v1/apps") return undefined;
      calls += 1;
      if (calls === 1)
        return Promise.resolve(
          Response.json({ items: [appEntry(1, "Before")] }),
        );
      return new Promise<Response>((resolve) => {
        finish = resolve;
      });
    });
    await expect.poll(() => option("Before")).toBeTruthy();

    document.dispatchEvent(new Event("visibilitychange"));
    await expect.poll(() => calls).toBe(2);
    await expect.poll(() => option("Before")).toBeUndefined();
    finish(Response.json({ items: [appEntry(2, "After")] }));
    await expect.poll(() => option("After")).toBeTruthy();
  });

  it("publication_changes_refresh_entries_without_a_payload", async () => {
    let calls = 0;
    const seen: Event[] = [];
    const record = (event: Event) => {
      seen.push(event);
    };
    window.addEventListener("stube:dynamic-apps-changed", record);
    try {
      showLauncher(dynamicManifest(), (url) => {
        if (url.pathname !== "/api/tables/v1/apps") return undefined;
        calls += 1;
        return Promise.resolve(
          Response.json({
            items: [appEntry(calls, `Version ${String(calls)}`)],
          }),
        );
      });
      await expect.poll(() => option("Version 1")).toBeTruthy();
      expect(calls).toBe(1);

      window.dispatchEvent(new Event("stube:dynamic-apps-changed"));
      await expect.poll(() => option("Version 2")).toBeTruthy();
      expect(calls).toBe(2);
      expect(seen).toHaveLength(1);
      expect(seen[0] && "detail" in seen[0]).toBe(false);
    } finally {
      window.removeEventListener("stube:dynamic-apps-changed", record);
    }
  });

  it("failed_refresh_clears_dynamic_entries_and_keeps_static_navigation", async () => {
    let calls = 0;
    const pending: ((response: Response) => void)[] = [];
    const { onopen } = showLauncher(dynamicManifest(), (url) => {
      if (url.pathname !== "/api/tables/v1/apps") return undefined;
      calls += 1;
      if (calls === 1)
        return Promise.resolve(
          Response.json({ items: [appEntry(1, "Home Inventory")] }),
        );
      return new Promise<Response>((resolve) => {
        pending.push(resolve);
      });
    });
    await expect.poll(() => option("Home Inventory")).toBeTruthy();
    expect(option("Tables")).toBeTruthy();

    await userEvent.keyboard("{Escape}");
    expect(document.querySelector("dialog")?.open).toBe(false);
    await userEvent.click(page.getByRole("button", { name: "Open launcher" }));
    await expect.poll(() => pending.length).toBeGreaterThan(0);
    await expect.poll(() => option("Home Inventory")).toBeUndefined();
    for (const resolve of pending.splice(0))
      resolve(problem(500, "urn:stube:problem:internal"));
    await microtasks();
    flushSync();

    expect(document.body.textContent).not.toContain("Home Inventory");
    expect(option("Tables")).toBeTruthy();
    const files = option("Files");
    if (!files) throw new Error("no Files");
    await userEvent.click(files);
    expect(onopen).toHaveBeenCalledWith(
      expect.objectContaining({ id: "files" }),
    );
  });

  it("disabled_or_unreadable_provider_is_not_fetched", async () => {
    const modules = [
      [filesFixture()],
      [filesFixture(), tablesModule({ authorized: false })],
    ];
    for (const list of modules) {
      const asked: string[] = [];
      showLauncher({ ...manifestFixture, modules: list }, (url) => {
        if (url.pathname !== "/api/tables/v1/apps") return undefined;
        asked.push(url.pathname);
        return Promise.resolve(
          Response.json({ items: [appEntry(1, "Home Inventory")] }),
        );
      });
      await microtasks();

      expect(asked).toEqual([]);
      expect(option("Home Inventory")).toBeUndefined();
      expect(option("Files")).toBeTruthy();
      await clearLauncher();
    }
  });

  it("invalid_targets_are_ignored_and_unknown_icons_use_a_built_in_fallback", async () => {
    const manifest = dynamicManifest();
    const items = [
      appEntry(1, "Home Inventory"),
      appEntry(2, "Patch Notes", "not-a-built-in-icon"),
      {
        id: `stube:photos:album:${uuid(3)}`,
        name: "Wrong Module",
        icon: "photos",
      },
      {
        id: "https://evil.example/app",
        name: "Remote Target",
        icon: "link",
      },
      {
        id: "stube:tables:app:not-a-uuid",
        name: "Malformed Target",
        icon: "grid",
      },
      {
        id: "stube:tables:app:0190aa00-0000-4000-8000-000000000004",
        name: "Version Four",
        icon: "grid",
      },
      appEntry(5, "   "),
      appEntry(6, "Control\nName"),
      appEntry(7, "Long".repeat(21)),
      appEntry(8, " Padded"),
    ];
    showLauncher(manifest, (url) =>
      url.pathname === "/api/tables/v1/apps"
        ? Promise.resolve(Response.json({ items }))
        : undefined,
    );
    await expect.poll(() => option("Home Inventory")).toBeTruthy();
    expect(option("Patch Notes")).toBeTruthy();
    for (const name of [
      "Wrong Module",
      "Remote Target",
      "Malformed Target",
      "Version Four",
      "Control",
      "Long",
      "Padded",
    ])
      expect(option(name)).toBeUndefined();
    expect(document.querySelectorAll("[role=option]")).toHaveLength(
      launcherApps(manifest).length + 2,
    );

    const use = option("Patch Notes")?.querySelector("use");
    const icon = use?.getAttribute("href")?.replace(/^.*#icon-/, "");
    expect(ICON_NAMES).toContain(icon);
    expect(option("Files")).toBeTruthy();
  });
});
