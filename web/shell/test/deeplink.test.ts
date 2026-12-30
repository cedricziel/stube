// @vitest-environment jsdom
import type { ApiAccess } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import { createObjects } from "../src/context/objects.ts";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";
import { openDeepLink, syncLocation } from "../src/desktop/deeplink.ts";
import type { ManifestModule } from "../src/boot/types.ts";
import { systemModules } from "../src/system.ts";
import { openLauncherApp } from "../src/launcher/apps.ts";
import { watchInput } from "../src/desktop/held-input.ts";
import { manifestFixture } from "./fixtures.ts";

const FOLDER = "stube:files:folder:0190aa00-0000-7000-8000-000000000001";
const FILE = "stube:files:file:0190aa00-0000-7000-8000-00000000000f";
const ORIGIN = "https://stube.example";

function setup(
  visible: Record<string, unknown> = {},
  modules: readonly ManifestModule[] = manifestFixture.modules,
) {
  let n = 0;
  const toasts = new Toasts();
  const windows = new Windows({
    area: { width: 1440, height: 900 },
    newId: () => `w_${String(++n)}`,
    toasts,
  });
  const api: ApiAccess = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: (_path, init) => {
      const { ids } = JSON.parse(init?.body as string) as { ids: string[] };
      return Promise.resolve(
        Response.json({
          items: ids.flatMap((id) => (visible[id] ? [visible[id]] : [])),
          not_found: ids.filter((id) => !visible[id]),
        }),
      );
    },
  };
  const { objects } = createObjects({
    api,
    modules: () => modules,
    windows,
    toasts,
  });
  const page = {
    location: { pathname: "/", search: "" },
    history: {
      state: null as unknown,
      replaceState: vi.fn((state: unknown, __: string, url: string) => {
        const parsed = new URL(url, ORIGIN);
        page.location = { pathname: parsed.pathname, search: parsed.search };
        page.history.state = state;
      }),
      pushState: vi.fn(),
      back: vi.fn(),
    },
    document: { title: "" },
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  };
  const env = { modules, windows, objects, toasts };
  const go = (path: string) => {
    const url = new URL(path, ORIGIN);
    page.location = { pathname: url.pathname, search: url.search };
    return openDeepLink(url.href, env);
  };
  return { windows, toasts, page, go, objects };
}

describe("deep links", () => {
  it("opens_module_route_from_app_path", async () => {
    const { windows, go } = setup();
    await go(`/app/files/folder/${FOLDER}?view=grid`);
    expect(windows.focusedEntry()?.route).toBe(
      `/files/folder/${FOLDER}?view=grid`,
    );
  });

  it("focuses_a_restored_window_at_the_same_route", async () => {
    const { windows, go } = setup();
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const first = windows.open(files, { route: "/files/folder/a" });
    windows.open(files, { route: "/files/folder/b" });
    await go("/app/files/folder/a");
    expect(windows.entries()).toHaveLength(2);
    expect(windows.focusedEntry()?.id).toBe(first);
  });

  it("a_link_to_another_view_moves_the_apps_latest_window", async () => {
    const { windows, go } = setup();
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const older = windows.open(files, { route: "/files/folder/a" });
    const latest = windows.open(files, {
      route: "/files/folder/b",
      newWindow: true,
    });
    await go("/app/files/folder/c");
    expect(windows.entries().map((e) => [e.id, e.route])).toEqual([
      [older, "/files/folder/a"],
      [latest, "/files/folder/c"],
    ]);
    expect(windows.focusedEntry()?.id).toBe(latest);
  });

  it("a_link_leaves_a_window_with_unfinished_input_and_opens_another", async () => {
    const { windows, go } = setup();
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const busy = windows.open(files, { route: "/files/folder/a" }) ?? "";
    windows.holder(busy, () => true);
    await go("/app/files/folder/c");
    expect(windows.entries().map((e) => e.route)).toEqual([
      "/files/folder/a",
      "/files/folder/c",
    ]);
  });

  it("a_link_does_not_move_the_only_window_an_app_may_have_from_its_input", async () => {
    const [files] = manifestFixture.modules;
    if (!files?.bundle) throw new Error("fixture has no module");
    const bundle = files.bundle;
    const single = {
      ...files,
      bundle: { ...bundle, windows: { ...bundle.windows, multi: false } },
    };
    const { windows, toasts, go } = setup({}, [single]);
    const busy = windows.open(single, { route: `/${single.id}/a` }) ?? "";
    windows.holder(busy, () => true);
    windows.minimise(busy);
    await go(`/app/${single.id}/b`);
    expect(windows.entries().map((e) => e.route)).toEqual([`/${single.id}/a`]);
    expect(windows.focusedEntry()?.id).toBe(busy);
    expect(toasts.list.map((t) => t.message)).toEqual([
      "Finish what you are typing in this window, then try again.",
    ]);
  });

  it("opening_an_item_or_an_app_keeps_the_input_of_the_only_window", async () => {
    const [files] = manifestFixture.modules;
    if (!files?.bundle) throw new Error("fixture has no module");
    const bundle = files.bundle;
    const single = {
      ...files,
      bundle: { ...bundle, windows: { ...bundle.windows, multi: false } },
    };
    const { windows, toasts, objects } = setup({}, [single]);
    const busy = windows.open(single, { route: `/${single.id}/a` }) ?? "";
    let held = true;
    windows.holder(busy, () => held);
    // A notification and a search result go this way.
    await objects.open({
      id: FOLDER,
      type: "files/folder",
      deep_link: `/${single.id}/b`,
    });
    windows.open(single, { route: `/${single.id}/c` });
    expect(windows.get(busy)?.route).toBe(`/${single.id}/a`);
    expect(toasts.list.map((t) => t.message)).toEqual([
      "Finish what you are typing in this window, then try again.",
    ]);
    held = false;
    windows.open(single, { route: `/${single.id}/c` });
    expect(windows.get(busy)?.route).toBe(`/${single.id}/c`);
  });

  it("open_anyway_moves_the_only_window_once_the_person_chooses_to", async () => {
    const [files] = manifestFixture.modules;
    if (!files?.bundle) throw new Error("fixture has no module");
    const bundle = files.bundle;
    const single = {
      ...files,
      bundle: { ...bundle, windows: { ...bundle.windows, multi: false } },
    };
    const { windows, toasts } = setup({}, [single]);
    const at = (name: string) => `/${single.id}/${name}`;
    const busy = windows.open(single, { route: at("a") }) ?? "";
    // The app's window: a view per route, with a field the person typed into.
    const frame = document.createElement("div");
    document.body.append(frame);
    const view = () => {
      frame.replaceChildren(document.createElement("input"));
    };
    view();
    const input = watchInput(frame);
    windows.holder(busy, input.holds);
    windows.onRoute(busy, view);
    const type = (text: string) => {
      const field = frame.querySelector("input");
      if (!field) throw new Error("no field");
      field.value = text;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    };

    type("Milk");
    windows.open(single, { route: at("b") });
    windows.open(single, { route: at("c") });
    // One notice, for the newer target; until it is used the text stays.
    expect(toasts.list.map((t) => t.action?.label)).toEqual(["Open anyway"]);
    expect(windows.get(busy)?.route).toBe(at("a"));
    expect(input.holds()).toBe(true);

    toasts.list[0]?.action?.run();
    expect(windows.get(busy)?.route).toBe(at("c"));
    expect(input.holds()).toBe(false);

    // Pressed after the window was closed, it opens a new one there.
    type("Eggs");
    windows.open(single, { route: at("d") });
    const later = toasts.list.at(-1)?.action;
    await windows.close(busy);
    later?.run();
    expect(windows.entries().map((e) => e.route)).toEqual([at("d")]);
    input.stop();
    frame.remove();
  });

  it("an_app_entry_of_the_launcher_keeps_the_input_of_a_window", () => {
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const { windows } = setup();
    const busy = windows.open(files, { route: "/files/folder/a" }) ?? "";
    windows.holder(busy, () => true);
    openLauncherApp(windows, {
      id: "files:b",
      name: "B",
      icon: "folder",
      module: files,
      route: "/folder/b",
    });
    expect(windows.entries().map((e) => e.route)).toEqual([
      "/files/folder/a",
      "/files/folder/b",
    ]);
  });

  it("a_link_brings_a_minimised_latest_window_back_into_view", async () => {
    const { windows, go } = setup();
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    const id = windows.open(files, { route: "/files/folder/a" }) ?? "";
    windows.minimise(id);
    await go("/app/files/folder/c");
    expect(windows.focusedEntry()?.id).toBe(id);
    expect(windows.focusedEntry()?.route).toBe("/files/folder/c");
  });

  it("the_app_root_with_a_slash_focuses_its_window", async () => {
    const { windows, go } = setup();
    const [files] = manifestFixture.modules;
    if (!files) throw new Error("fixture has no module");
    windows.open(files);
    await go("/app/files/");
    expect(windows.entries()).toHaveLength(1);
  });

  it("unavailable_app_shows_notice", async () => {
    const { windows, toasts, go } = setup();
    await go("/app/notes/note/x");
    expect(windows.entries()).toEqual([]);
    expect(toasts.list.map((t) => t.message)).toEqual([
      "This app is not available in this household.",
    ]);
  });

  it("system_app_link_opens_the_app_at_its_route", async () => {
    const { windows, go } = setup({}, [
      ...manifestFixture.modules,
      ...systemModules(),
    ]);
    await go("/app/system/settings/sessions");
    expect(windows.focusedEntry()?.route).toBe("/system:settings/sessions");
    // The shell writes this form back to the address bar; a reload opens it again.
    await go("/app/system:settings/profile");
    expect(windows.entries()).toHaveLength(1);
    expect(windows.focusedEntry()?.route).toBe("/system:settings/profile");
  });

  it("settings_and_admin_answer_to_their_short_addresses", async () => {
    const { windows, go } = setup({}, [
      ...manifestFixture.modules,
      ...systemModules(),
    ]);
    await go("/app/settings");
    expect(windows.focusedEntry()?.route).toBe("/system:settings");
    await go("/app/admin/members");
    expect(windows.focusedEntry()?.route).toBe("/system:admin/members");
    expect(windows.entries()).toHaveLength(2);
  });

  it("system_app_missing_from_manifest_shows_notice", async () => {
    const { windows, toasts, go } = setup();
    await go("/app/system/admin/members");
    expect(windows.entries()).toEqual([]);
    expect(toasts.list.map((t) => t.message)).toEqual([
      "This app is not available in this household.",
    ]);
  });

  it("open_query_resolves_and_opens_window", async () => {
    const { windows, go } = setup({
      [FOLDER]: {
        id: FOLDER,
        type: "files/folder",
        title: "Holidays",
        deep_link: `/files/folder/${FOLDER}`,
      },
    });
    await go(`/?open=${FOLDER}`);
    expect(windows.focusedEntry()?.route).toBe(`/files/folder/${FOLDER}`);
  });

  it("open_query_for_invisible_object_toasts_not_found", async () => {
    const { windows, toasts, go } = setup();
    await go(`/?open=${FILE}`);
    expect(windows.entries()).toEqual([]);
    expect(toasts.list.map((t) => t.message)).toEqual([
      "This item was not found.",
    ]);
  });

  it("open_query_is_removed_from_url", async () => {
    const { windows, page, go } = setup({
      [FOLDER]: {
        id: FOLDER,
        type: "files/folder",
        title: "Holidays",
        deep_link: `/files/folder/${FOLDER}`,
      },
    });
    await go(`/?open=${FOLDER}`);
    syncLocation(windows, page);
    expect(page.history.replaceState).toHaveBeenCalledWith(
      expect.objectContaining({ route: `/files/folder/${FOLDER}` }),
      "",
      `/app/files/folder/${FOLDER}`,
    );

    const other = setup();
    await other.go(`/?open=${FILE}`);
    syncLocation(other.windows, other.page);
    expect(other.page.location).toEqual({ pathname: "/", search: "" });
  });

  it("url_and_title_follow_the_focused_window", async () => {
    const { windows, page, go } = setup();
    await go("/app/files/folder/a");
    syncLocation(windows, page);
    expect(page.document.title).toBe("Files · Stube");
    const id = windows.focusedEntry()?.id ?? "";
    windows.navigate(id, "/folder/b");
    expect(page.location.pathname).toBe("/app/files/folder/b");
    const calls = page.history.replaceState.mock.calls.length;
    windows.setBadge(id, 3);
    expect(page.history.replaceState).toHaveBeenCalledTimes(calls);
  });
});
