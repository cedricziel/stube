import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  nodePath,
} from "./fixtures.ts";

const DOCS = node(folderId(3), "Docs");
const TRACK = node(fileId(41), "track.flac", { media_type: "audio/flac" });
const LARGE_VIDEO = node(fileId(44), "home-video.mp4", {
  media_type: "video/mp4",
  size: 64 * 1024 * 1024 + 1,
});
const PHOTO = node(fileId(45), "photo.jpg", { media_type: "image/jpeg" });
const ARCHIVE = node(fileId(42), "archive.7z", {
  media_type: "application/x-7z-compressed",
  size: 2048,
});
const NOTES = node(fileId(43), "notes.txt", { media_type: "text/plain" });
const content = (id: string): string =>
  `GET /api/files/v1/files/${pathId(id)}/content?disposition=inline`;
const HOUSEHOLD_MODULES = "GET /api/v1/household/modules";
const UI_MANIFEST = "GET /api/v1/ui/manifest";
const HOME_CHANGES =
  "GET /api/files/v1/spaces/sp_home/changes?since=s1&max_changes=500";

function manifestModule(
  id: string,
  name: string,
  mime: string,
  route: string,
  options: {
    bundle?: boolean;
    authorized?: boolean;
    names?: Record<string, string>;
  } = {},
) {
  return {
    id,
    version: "0.1.0",
    authorized: options.authorized ?? true,
    bundle: options.bundle === false ? null : {},
    surface: {
      nav: { name, icon: id, ...(options.names && { names: options.names }) },
      routes: [route],
      open_with: [{ mime, route }],
      share_targets: [],
    },
  };
}

/** Files, Music and Photos are enabled; each says which types it opens. */
const MODULES = {
  [HOUSEHOLD_MODULES]: {
    items: [
      {
        id: "files",
        version: "0.1.0",
        enabled: true,
        protocols: [],
        surface: {
          nav: { name: "Files", icon: "files" },
          routes: ["/files/folder/{id}", "/files/file/{id}"],
          open_with: [{ mime: "*/*", route: "/files/file/{id}" }],
          share_targets: [],
        },
      },
      {
        id: "music",
        version: "0.1.0",
        enabled: true,
        protocols: [],
        surface: {
          nav: { name: "Music", icon: "music" },
          routes: ["/music/track/{id}"],
          open_with: [{ mime: "audio/*", route: "/music/track/{id}" }],
          share_targets: [],
        },
      },
      {
        id: "photos",
        version: "0.1.0",
        enabled: true,
        protocols: [],
        surface: {
          nav: { name: "Photos", icon: "photos" },
          routes: ["/photos/file/{id}"],
          open_with: [{ mime: "image/*", route: "/photos/file/{id}" }],
          share_targets: [],
        },
      },
    ],
  },
  [UI_MANIFEST]: {
    modules: [
      manifestModule("files", "Files", "*/*", "/files/file/{id}"),
      manifestModule("music", "Music", "audio/*", "/music/track/{id}"),
      manifestModule("photos", "Photos", "image/*", "/photos/file/{id}"),
    ],
  },
  [HOME_CHANGES]: {
    created: [],
    updated: [],
    destroyed: [],
    new_state: "s1",
    has_more: false,
  },
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function open(route: string, api: Record<string, unknown>, locale = "en") {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route,
    session: { locale },
    api: { ...SPACES, ...MODULES, ...api },
  });
  // German loads its texts first.
  const handle = mount(el, ctx);
  cleanup.push(async () => (await handle).unmount());
  return { el, ctx };
}

const found = <T extends Element>(el: Element, selector: string): Promise<T> =>
  waitFor(() => {
    const match = el.querySelector<T>(selector);
    if (!match) throw new Error(`no ${selector}`);
    return match;
  });

describe("Open with", () => {
  it("names_apps_and_keys_in_the_readers_language", async () => {
    const { el } = open(
      `/folder/${DOCS.id}`,
      {
        ...folder(DOCS, [TRACK], [node(HOME, "")]),
        [UI_MANIFEST]: {
          modules: [
            manifestModule("music", "Music", "audio/*", "/music/track/{id}", {
              names: { de: "Musik" },
            }),
          ],
        },
      },
      "de-AT",
    );
    const row = await found<HTMLElement>(el, "[role=listbox] [data-node]");
    // jsdom has no popovers, which the menu opens in.
    HTMLElement.prototype.showPopover = () => undefined;
    cleanup.push(() =>
      Reflect.deleteProperty(HTMLElement.prototype, "showPopover"),
    );

    fireEvent.contextMenu(row);
    await waitFor(() => {
      expect(el.textContent).toContain("Mit Musik öffnen");
    });
    const remove = el.querySelector(
      "[role=menuitem][aria-keyshortcuts=Delete]",
    );
    expect(remove?.textContent).toContain("Entf");
    expect(remove?.textContent).not.toContain("Delete");
  });

  it("opening_audio_delegates_to_music", async () => {
    const { el, ctx } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [TRACK], [node(HOME, "")]),
    });
    const list = await found<HTMLElement>(el, "[role=listbox] [data-node]");
    // Enter asks the shell, which picks the module for the type: Music for audio.
    fireEvent.keyDown(list.closest("[role=listbox]") ?? list, { key: "Enter" });
    expect(ctx.calls.objects).toEqual([TRACK.id]);

    // "Open with" lists every enabled module that takes audio, best match first.
    fireEvent.click(list);
    const menu = await waitFor(() => {
      const items = [
        ...el.querySelectorAll<HTMLElement>("[role=menu] [role=menuitem]"),
      ].filter((item) => item.closest("[aria-label='Open with']"));
      if (items.length === 0) throw new Error("no Open with menu");
      return items;
    });
    expect(menu.map((item) => item.textContent.trim())).toEqual([
      "Music",
      "Files",
    ]);
    menu[0]?.click();
    await waitFor(() => {
      expect(ctx.calls.openModule).toEqual([
        { moduleId: "music", path: `/track/${TRACK.id}` },
      ]);
    });
  });

  it("hides_unbuilt_and_unauthorized_openers_but_keeps_files_preview", async () => {
    const manifest = {
      modules: [
        manifestModule("files", "Files", "*/*", "/files/file/{id}"),
        manifestModule("music", "Music", "audio/*", "/music/track/{id}", {
          bundle: false,
        }),
        manifestModule(
          "restricted",
          "Restricted",
          "audio/*",
          "/restricted/track/{id}",
          { authorized: false },
        ),
      ],
    };
    const { el, ctx } = open(`/folder/${DOCS.id}`, {
      ...folder(DOCS, [TRACK], [node(HOME, "")]),
      [UI_MANIFEST]: manifest,
    });
    const list = await found<HTMLElement>(el, "[role=listbox] [data-node]");

    fireEvent.click(list);
    const menu = await waitFor(() => {
      const items = [
        ...el.querySelectorAll<HTMLElement>("[role=menu] [role=menuitem]"),
      ].filter((item) => item.closest("[aria-label='Open with']"));
      if (items.length === 0) throw new Error("no Open with menu");
      return items;
    });
    expect(menu.map((item) => item.textContent.trim())).toEqual(["Files"]);
    expect(ctx.calls.api).toContain(UI_MANIFEST);
    expect(ctx.calls.api).not.toContain(HOUSEHOLD_MODULES);

    menu[0]?.click();
    await waitFor(() => {
      expect(ctx.calls.openModule).toEqual([
        { moduleId: "files", path: `/file/${TRACK.id}` },
      ]);
    });
  });

  it("explicit_audio_preview_uses_the_files_content_route", async () => {
    const { el, ctx } = open(`/file/${TRACK.id}`, {
      [nodePath(TRACK.id)]: TRACK,
    });
    const mediaUrl = vi.fn((path: string) => `http://stube.test${path}`);
    Object.assign(ctx.api, { mediaUrl });
    const audio = await found<HTMLAudioElement>(el, "audio[controls]");

    expect(audio.src).toBe(
      `http://stube.test${content(TRACK.id).slice("GET ".length)}`,
    );
    expect(mediaUrl).toHaveBeenCalledWith(
      content(TRACK.id).slice("GET ".length),
    );
    expect(ctx.calls.api).not.toContain(content(TRACK.id));
    expect(ctx.calls.api.some((path) => path.includes("music"))).toBe(false);
  });

  it("large_video_seeks_via_partial_content", async () => {
    const { el, ctx } = open(`/file/${LARGE_VIDEO.id}`, {
      [nodePath(LARGE_VIDEO.id)]: LARGE_VIDEO,
    });
    const mediaUrl = vi.fn((path: string) => `http://stube.test${path}`);
    Object.assign(ctx.api, { mediaUrl });

    const video = await found<HTMLVideoElement>(el, "video[controls]");

    expect(video.src).toBe(
      `http://stube.test${content(LARGE_VIDEO.id).slice("GET ".length)}`,
    );
    expect(mediaUrl).toHaveBeenCalledWith(
      content(LARGE_VIDEO.id).slice("GET ".length),
    );
    expect(ctx.calls.api).not.toContain(content(LARGE_VIDEO.id));
  });

  it.each([
    { file: TRACK, tag: "audio" },
    { file: LARGE_VIDEO, tag: "video" },
  ])("native $tag failure_offers_retry_and_download", async ({ file, tag }) => {
    const { el } = open(`/file/${file.id}`, {
      [nodePath(file.id)]: file,
    });
    const media = await found<HTMLMediaElement>(el, `${tag}[controls]`);

    fireEvent.error(media);
    const alert = await found<HTMLElement>(el, '[role="alert"]');
    expect(alert.textContent).toContain("preview could not be loaded");
    expect(el.querySelector("button.download")).not.toBeNull();

    fireEvent.click(await found<HTMLButtonElement>(el, "button.retry-preview"));
    await waitFor(() => {
      const retried = el.querySelector(`${tag}[controls]`);
      if (!retried || retried === media) throw new Error("media did not retry");
    });
  });

  it("basic_image_preview_keeps_the_safe_blob_path", async () => {
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:photo");
    const { el, ctx } = open(`/file/${PHOTO.id}`, {
      [nodePath(PHOTO.id)]: PHOTO,
      [content(PHOTO.id)]: () => new Response(new Uint8Array([0xff, 0xd8])),
    });

    const image = await found<HTMLImageElement>(el, "img");

    expect(image.src).toMatch(/^blob:/);
    expect(ctx.calls.api).toContain(content(PHOTO.id));
  });

  it("unknown_type_offers_download_only", async () => {
    const asked: string[] = [];
    const { el } = open(`/file/${ARCHIVE.id}`, {
      [nodePath(ARCHIVE.id)]: ARCHIVE,
      [content(ARCHIVE.id)]: () => {
        asked.push("inline");
        return new Response("never");
      },
    });
    const download = await found<HTMLButtonElement>(el, "button.download");
    expect(download.textContent).toContain("Download");
    expect(el.textContent).toContain("archive.7z");
    expect(
      el.querySelector("img, audio, video, iframe, object, pre"),
    ).toBeNull();
    expect(asked).toEqual([]);
  });

  it("text_shows_inline", async () => {
    const { el, ctx } = open(`/file/${NOTES.id}`, {
      [nodePath(NOTES.id)]: NOTES,
      [content(NOTES.id)]: () =>
        new Response("Milk, eggs", {
          headers: { "content-type": "text/plain" },
        }),
    });
    const text = await found<HTMLElement>(el, "pre");
    expect(text.textContent).toBe("Milk, eggs");
    await waitFor(() => {
      expect(ctx.calls.window).toContainEqual(["setTitle", "notes.txt"]);
    });
  });

  const SHARED = node(fileId(46), "route.md", { media_type: "text/markdown" });

  it("a_note_is_inert_text_where_there_are_no_workers", async () => {
    const source = [
      "# Bridge",
      '<img src=x onerror="window.pwned=1">',
      "<script>window.pwned=1</script>",
      "[map](javascript:window.pwned=1)",
    ].join("\n");
    const { el } = open(`/file/${SHARED.id}`, {
      [nodePath(SHARED.id)]: SHARED,
      [content(SHARED.id)]: () =>
        new Response(source, {
          headers: { "content-type": "text/markdown" },
        }),
    });

    const text = await found<HTMLElement>(el, "pre");

    expect(text.textContent).toBe(source);
    // Only the pieces of lines, which hold text and nothing else.
    expect(text.querySelectorAll(":not(pre > span)")).toHaveLength(0);
    expect(el.querySelector("img, script, a, h1, iframe")).toBeNull();
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });

  it("large_markdown_offers_download_only", async () => {
    const large = { ...SHARED, size: 1024 * 1024 + 1 };
    const { el, ctx } = open(`/file/${large.id}`, {
      [nodePath(large.id)]: large,
    });

    await found<HTMLButtonElement>(el, "button.download");

    expect(el.querySelector("pre")).toBeNull();
    expect(ctx.calls.api).not.toContain(content(large.id));
  });
});
