import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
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
const ARCHIVE = node(fileId(42), "archive.7z", {
  media_type: "application/x-7z-compressed",
  size: 2048,
});
const NOTES = node(fileId(43), "notes.txt", { media_type: "text/plain" });
const content = (id: string): string =>
  `GET /api/files/v1/files/${pathId(id)}/content?disposition=inline`;

/** Files, Music and Photos are enabled; each says which types it opens. */
const MODULES = {
  "GET /api/v1/household/modules": {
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
};

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(route: string, api: Record<string, unknown>) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route,
    api: { ...SPACES, ...MODULES, ...api },
  });
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  return { el, ctx };
}

const found = <T extends Element>(el: Element, selector: string): Promise<T> =>
  waitFor(() => {
    const match = el.querySelector<T>(selector);
    if (!match) throw new Error(`no ${selector}`);
    return match;
  });

describe("Open with", () => {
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
});
