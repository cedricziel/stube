import type { ApiAccess } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import type { ManifestModule } from "../src/boot/types.ts";
import { createObjects } from "../src/context/objects.ts";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";
import { filesFixture } from "./fixtures.ts";

const files = filesFixture();

const app = (
  id: string,
  openWith: [string, string][],
  multi = true,
): ManifestModule => ({
  ...files,
  id,
  surface: {
    ...files.surface,
    nav: { name: id, icon: id },
    routes: [`/${id}/{id}`],
    open_with: openWith.map(([mime, route]) => ({ mime, route })),
  },
  bundle: { ...files.bundle, windows: { multi } },
});

const modules = [
  files,
  app("photos", [["image/*", "/photos/view/{id}"]]),
  app("raw", [["image/x-canon-cr2", "/raw/edit/{id}"]]),
  app("notes", [], false),
];

const FILE = "stube:files:file:0190aa00-0000-7000-8000-00000000000f";
const ALBUM = "stube:photos:album:0190aa00-0000-7000-8000-00000000000a";

function setup(
  visible: Record<string, unknown> = {},
  adjust: (m: ManifestModule) => ManifestModule = (m) => m,
  extraModules: ManifestModule[] = [],
) {
  let n = 0;
  const toasts = new Toasts();
  const windows = new Windows({
    area: { width: 1440, height: 900 },
    newId: () => `w_${String(++n)}`,
    toasts,
  });
  const requests: unknown[] = [];
  const api: ApiAccess = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: vi.fn((path: string, init?: RequestInit) => {
      expect([path, init?.method]).toEqual(["/api/v1/objects/resolve", "POST"]);
      const { ids } = JSON.parse(init?.body as string) as { ids: string[] };
      requests.push(ids);
      return Promise.resolve(
        Response.json({
          items: ids.flatMap((id) => (visible[id] ? [visible[id]] : [])),
          not_found: ids.filter((id) => !visible[id]),
        }),
      );
    }),
  };
  const { objects, openModule } = createObjects({
    api,
    modules: () => [...modules, ...extraModules].map(adjust),
    windows,
    toasts,
  });
  const opened = () =>
    windows.desktop.windows.map((w) => [w.app, windows.get(w.id)?.route]);
  return { windows, toasts, objects, openModule, opened, requests };
}

const summary = (id: string, type: string, deep: string, mime?: string) => ({
  id,
  type,
  title: "Item",
  subtitle: null,
  icon: "file",
  mime: mime ?? null,
  updated_at: "2026-12-01T00:00:00Z",
  deep_link: deep,
  web_url: null,
});

describe("ctx.objects", () => {
  it.each(["item", "chore"])("a_task_opens_at_its_row: %s", async (kind) => {
    const { objects, opened } = setup({}, undefined, [app("tasks", [], false)]);
    const uuid = "0190aa00-0000-7000-8000-00000000000b";
    const list = `/tasks/lists/stube:tasks:list:${uuid}`;
    const id = `stube:tasks:${kind}:0190aa00-0000-7000-8000-00000000000c`;
    const type = `tasks/${kind}`;

    await objects.open({ id, type, deep_link: list });
    expect(opened()).toEqual([
      ["tasks", `${list}?task=0190aa00-0000-7000-8000-00000000000c`],
    ]);
    // A list has no row, and an address that names one already stays.
    for (const ref of [
      { id: list.slice(13), type: "tasks/list", deep_link: list },
      { id, type, deep_link: `${list}?task=x` },
    ]) {
      await objects.open(ref);
      expect(opened()).toEqual([["tasks", ref.deep_link]]);
    }
  });

  it("open_with_prefers_specific_mime", async () => {
    const { objects, opened } = setup({
      [FILE]: summary(FILE, "files/file", `/files/file/${FILE}`),
    });
    await objects.open(
      { id: FILE, type: "files/file" },
      { mime: "image/jpeg" },
    );
    await objects.open(
      { id: FILE, type: "files/file" },
      { mime: "image/x-canon-cr2" },
    );
    await objects.open(
      { id: FILE, type: "files/file" },
      { mime: "text/plain" },
    );
    expect(opened()).toEqual([
      ["files", `/files/file/${FILE}`],
      ["raw", `/raw/edit/${FILE}`],
      ["photos", `/photos/view/${FILE}`],
    ]);
  });

  it("mime_matching_ignores_case_and_parameters", async () => {
    const { objects, opened } = setup({
      [FILE]: summary(FILE, "files/file", `/files/file/${FILE}`),
    });
    await objects.open(FILE, { mime: "Image/PNG; charset=binary" });
    expect(opened()).toEqual([["photos", `/photos/view/${FILE}`]]);
  });

  it("skips_handlers_the_session_may_not_read", async () => {
    const { objects, opened } = setup(
      { [FILE]: summary(FILE, "files/file", `/files/file/${FILE}`) },
      (m) => (m.id === "photos" ? { ...m, authorized: false } : m),
    );
    await objects.open(FILE, { mime: "image/png" });
    expect(opened()).toEqual([["files", `/files/file/${FILE}`]]);
  });

  it("resolves_ids_and_opens_the_deep_link", async () => {
    const { objects, opened, requests } = setup({
      [ALBUM]: summary(ALBUM, "photos/album", `/photos/album/${ALBUM}`),
    });
    await objects.open(ALBUM);
    expect(requests).toEqual([[ALBUM]]);
    expect(opened()).toEqual([["photos", `/photos/album/${ALBUM}`]]);
  });

  it("file_objects_open_by_their_mime", async () => {
    const { objects, opened } = setup({
      [FILE]: summary(FILE, "files/file", `/files/file/${FILE}`, "image/png"),
    });
    await objects.open(FILE);
    expect(opened()).toEqual([["photos", `/photos/view/${FILE}`]]);
  });

  it("falls_back_to_files_when_music_advertises_without_a_bundle", async () => {
    const { objects, opened } = setup(
      {
        [FILE]: summary(
          FILE,
          "files/file",
          `/files/file/${FILE}`,
          "audio/mpeg",
        ),
      },
      (module) =>
        module.id === "music" ? { ...module, bundle: null } : module,
      [app("music", [["audio/*", "/music/track/{id}"]])],
    );

    await objects.open(FILE);

    expect(opened()).toEqual([["files", `/files/file/${FILE}`]]);
  });

  it("ref_with_deep_link_skips_resolution", async () => {
    const { objects, opened, requests } = setup();
    await objects.open({
      id: ALBUM,
      type: "photos/album",
      deep_link: `/photos/album/${ALBUM}`,
    });
    expect(requests).toEqual([]);
    expect(opened()).toEqual([["photos", `/photos/album/${ALBUM}`]]);
  });

  it("invisible_object_toasts_not_found", async () => {
    const { objects, opened, toasts } = setup();
    await objects.open(FILE);
    expect(opened()).toEqual([]);
    expect(toasts.list).toMatchObject([
      { message: "This item was not found.", kind: "error" },
    ]);
  });

  it("deep_link_of_a_module_not_enabled_toasts", async () => {
    const { objects, opened, toasts } = setup();
    await objects.open({
      id: "stube:music:album:0190aa00-0000-7000-8000-000000000001",
      type: "music/album",
      deep_link: "/music/album/x",
    });
    expect(opened()).toEqual([]);
    expect(toasts.list).toMatchObject([
      { message: "The app for this item is not available.", kind: "error" },
    ]);
  });

  it("resolve_returns_refs_in_request_order", async () => {
    const { objects } = setup({
      [ALBUM]: summary(ALBUM, "photos/album", "/photos/album/a"),
      [FILE]: summary(FILE, "files/file", "/files/file/f", "image/png"),
    });
    await expect(objects.resolve([FILE, ALBUM])).resolves.toEqual([
      {
        id: FILE,
        type: "files/file",
        title: "Item",
        mime: "image/png",
        deep_link: "/files/file/f",
      },
      {
        id: ALBUM,
        type: "photos/album",
        title: "Item",
        deep_link: "/photos/album/a",
      },
    ]);
  });
});

describe("ctx.openModule", () => {
  it("single_window_module_is_focused", async () => {
    const { openModule, windows, opened } = setup();
    await openModule("notes", "/today");
    await openModule("files");
    await openModule("notes", undefined, { newWindow: true });
    expect(opened()).toEqual([
      ["notes", "/notes/today"],
      ["files", "/files"],
    ]);
    expect(windows.focusedEntry()?.module.id).toBe("notes");
  });

  it("multi_window_module_opens_another_window_on_request", async () => {
    const { openModule, opened } = setup();
    await openModule("files", "/folder/a");
    await openModule("files");
    await openModule("files", undefined, { newWindow: true });
    expect(opened()).toEqual([
      ["files", "/files"],
      ["files", "/files/folder/a"],
    ]);
  });

  it("rejects_at_the_window_limit", async () => {
    const { openModule } = setup();
    for (let i = 0; i < 24; i++)
      await openModule("files", undefined, { newWindow: true });
    await expect(
      openModule("files", undefined, { newWindow: true }),
    ).rejects.toMatchObject({ name: "QuotaExceededError" });
  });

  it("unknown_module_rejects", async () => {
    const { openModule } = setup();
    await expect(openModule("music")).rejects.toThrow("music");
    await expect(openModule("files", "//evil.example")).rejects.toThrow(
      TypeError,
    );
  });
});
