import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
} from "./fixtures.ts";

const TRIP = node(folderId(20), "Trip");
const DAY = node(folderId(21), "Day 1");
const BEACH = node(fileId(22), "beach.jpg", { media_type: "image/jpeg" });
const archive = (id: string): string =>
  `GET /api/files/v1/folders/${pathId(id)}/archive`;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

const crumbs = (el: HTMLElement): string[] =>
  [...el.querySelectorAll("nav[aria-label=Breadcrumb] li")].map((li) =>
    li.textContent.trim(),
  );

const rows = (el: HTMLElement): string[] =>
  [...el.querySelectorAll<HTMLElement>("[data-node]")].map(
    (row) => row.dataset["node"] ?? "",
  );

describe("Link mode", () => {
  it("file_only_link_host_hides_zip", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: { kind: "open", objects: [{id:TRIP.id,type:"files/folder"}] },
      api: folder(TRIP,[BEACH]),
      save: () => Promise.resolve({saved:true}),
    });
    const handle = mount(el,ctx);
    cleanup.push(() => handle.unmount());
    await waitFor(() => {expect(rows(el)).toEqual([BEACH.id]);});
    expect(el.textContent).not.toContain("Download folder");
  });

  it("link_mode_is_read_only_rooted_at_link", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: "/",
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: TRIP.id, type: "files/folder" }],
      },
      api: {
        // The server may name ancestors above the link; they are never shown.
        ...folder(TRIP, [DAY, BEACH], [node(HOME, "")]),
        ...folder(DAY, [], [node(HOME, ""), TRIP]),
        [archive(TRIP.id)]: () =>
          new Response("PK", {
            headers: { "content-type": "application/zip" },
          }),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await waitFor(() => {
      expect(rows(el)).toEqual([DAY.id, BEACH.id]);
    });
    expect(crumbs(el)).toEqual(["Trip"]);
    // Read-only: no places, no upload, no new folder, no details, no sharing.
    expect(el.querySelector("nav[aria-label=Places]")).toBeNull();
    for (const label of ["Upload", "New folder", "Details", "Places"])
      expect(el.querySelector(`button[aria-label="${label}"]`)).toBeNull();
    // Nothing a link may not read was asked for.
    expect(
      ctx.calls.api.filter((call) =>
        /\/spaces|\/changes|\/settings|\/household|\/shares|\/authz/.test(call),
      ),
    ).toEqual([]);

    // The folder downloads as one ZIP named after it.
    const saved: string[] = [];
    const from: string[] = [];
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push(this.download);
      from.push(new URL(this.href).protocol);
    });
    const download = [...el.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === "Download folder",
    );
    if (!download) throw new Error("no Download folder");
    fireEvent.click(download);
    await waitFor(() => {
      expect(saved).toEqual(["Trip.zip"]);
    });
    expect(ctx.calls.api).toContain(archive(TRIP.id));
    // A link signs its requests in the page, which a browser's own download would not.
    expect(from).toEqual(["blob:"]);

    // Opening a subfolder stays inside the link; the trail starts at its root.
    const listbox = el.querySelector<HTMLElement>("[role=listbox]");
    if (!listbox) throw new Error("no list");
    fireEvent.keyDown(listbox, { key: "Enter" });
    await waitFor(() => {
      expect(crumbs(el)).toEqual(["Trip", "Day 1"]);
    });
    expect(ctx.calls.navigate.at(-1)?.path).toBe(`/folder/${DAY.id}`);
  });

  it("link_trail_never_climbs_above_its_root", async () => {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      route: `/folder/${DAY.id}`,
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [{ id: TRIP.id, type: "files/folder" }],
      },
      api: {
        // A path that does not name the link's root leaves nothing to show above the folder.
        ...folder(TRIP, [DAY, BEACH]),
        ...folder(DAY, [], [node(HOME, "")]),
      },
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());

    await waitFor(() => {
      expect(crumbs(el)).toEqual(["Day 1"]);
    });
    // Nothing above the root offers a way up.
    expect(el.querySelectorAll("nav[aria-label=Breadcrumb] a")).toHaveLength(0);
  });

  const NAS = node(fileId(23), "scan.pdf", {
    media_type: "application/pdf",
    origin: "external",
  });

  function open(
    root: ReturnType<typeof node>,
    api: Record<string, unknown>,
    streamUrl?: (path: string) => string | undefined,
  ) {
    const el = document.createElement("div");
    document.body.append(el);
    const ctx = filesContext({
      session: { kind: "link" },
      intent: {
        kind: "open",
        objects: [
          { id: root.id, type: `files/${root.kind}` },
        ],
      },
      api,
      ...(streamUrl ? { streamUrl } : {}),
    });
    const handle = mount(el, ctx);
    cleanup.push(() => handle.unmount());
    return { el, ctx };
  }

  const button = (el: HTMLElement, name: string) =>
    [...el.querySelectorAll("button")].find(
      (b) => b.textContent.trim() === name,
    );

  it("names a mounted file and says the ZIP leaves it out", async () => {
    const { el } = open(TRIP, folder(TRIP, [BEACH, NAS]));
    await waitFor(() => {
      expect(rows(el)).toEqual([BEACH.id, NAS.id]);
    });
    const row = (id: string) =>
      el.querySelector(`[data-node="${id}"]`)?.textContent;
    expect(row(NAS.id)).toContain("Can't be downloaded from this link");
    expect(row(BEACH.id)).not.toContain("Can't be downloaded");
    expect(el.textContent).toContain(
      "Some files can't be downloaded from this link and are not in the ZIP.",
    );
    expect(button(el, "Download folder")).toBeDefined();
  });

  it("offers no ZIP of a mounted folder", async () => {
    const mounted = { ...TRIP, origin: "external" as const };
    const { el } = open(mounted, folder(mounted, [NAS]));
    await waitFor(() => {
      expect(rows(el)).toEqual([NAS.id]);
    });
    expect(button(el, "Download folder")).toBeUndefined();
    expect(el.textContent).toContain(
      "These files can't be downloaded from this link.",
    );
  });

  it("offers no download and reads nothing of a mounted file", async () => {
    const { el, ctx } = open(NAS, folder(NAS, []));
    await waitFor(() => {
      expect(el.textContent).toContain("Can't be downloaded from this link");
    });
    expect(button(el, "Download")).toBeUndefined();
    expect(ctx.calls.api.filter((call) => call.includes("/content"))).toEqual(
      [],
    );
  });

  /** A media element sends no bearer token, so a link reads the bytes itself. */
  it("plays audio from bytes the page read with the link's token", async () => {
    const song = node(fileId(24), "toast.mp3", { media_type: "audio/mpeg" });
    const content = `GET /api/files/v1/files/${pathId(song.id)}/content?disposition=inline`;
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:toast");
    vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    const { el, ctx } = open(song, {
      ...folder(song, []),
      [content]: () =>
        new Response("ID3", { headers: { "content-type": "audio/mpeg" } }),
    });
    await waitFor(() => {
      expect(el.querySelector("audio")?.getAttribute("src")).toBe("blob:toast");
    });
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockReturnValue();
    const save = button(el, "Download");
    if (!save) throw new Error("no Download");
    fireEvent.click(save);
    expect(ctx.calls.api.filter((call) => call.includes("/content"))).toEqual([
      content,
    ]);
  });

  /** The share page allows no frames, so a framed preview would stay blank. */
  it("offers a PDF as a download only", async () => {
    const paper = node(fileId(25), "invitation.pdf", {
      media_type: "application/pdf",
    });
    const { el, ctx } = open(paper, folder(paper, []));
    await waitFor(() => {
      expect(button(el, "Download")).toBeDefined();
    });
    expect(el.textContent).toContain("Download it to open it.");
    expect(el.querySelector("iframe")).toBeNull();
    expect(ctx.calls.api.filter((call) => call.includes("/content"))).toEqual(
      [],
    );
  });

  it("says the ZIP leaves files out that lie deeper in the folder", async () => {
    const { el } = open(TRIP, {
      ...folder(TRIP, [DAY, BEACH]),
      ...folder(DAY, [NAS]),
    });
    await waitFor(() => {
      expect(el.textContent).toContain("are not in the ZIP.");
    });
  });

  it.each([
    ["video/mp4", "Download to watch", "video"],
    ["audio/mpeg", "Download to listen", "audio"],
  ])("offers a large %s file to download, not a player", async (type, say, tag) => {
    const film = node(fileId(26), "film", {
      media_type: type,
      size: 20 * 1024 * 1024,
    });
    const { el, ctx } = open(film, folder(film, []));
    await waitFor(() => {
      expect(button(el, say)).toBeDefined();
    });
    expect(el.querySelector(tag)).toBeNull();
    expect(button(el, "Download")).toBeUndefined();
    expect(ctx.calls.api.filter((call) => call.includes("/content"))).toEqual(
      [],
    );
  });

  it.each([
    ["video/mp4", "video"],
    ["audio/mpeg", "audio"],
  ])("plays a large %s file from a host's stream address", async (type, tag) => {
    const film = node(fileId(26), "film", {
      media_type: type,
      size: 500 * 1024 * 1024,
    });
    const content = `/api/files/v1/files/${pathId(film.id)}/content`;
    const asked: string[] = [];
    const { el, ctx } = open(
      film,
      {
        ...folder(film, []),
        [`GET ${content}`]: () => new Response("bytes"),
      },
      (path) => {
        asked.push(path);
        return "https://stube.example/s/media/page/film";
      },
    );
    // A video asks for its first picture, so that a phone does not show an empty area.
    const start = tag === "video" ? "#t=0.001" : "";
    await waitFor(() => {
      expect(el.querySelector(tag)?.getAttribute("src")).toBe(
        `https://stube.example/s/media/page/film${start}`,
      );
    });
    // On the page, not in a phone's full-screen player.
    if (tag === "video")
      expect(el.querySelector(tag)?.hasAttribute("playsinline")).toBe(true);
    expect(asked).toEqual([`${content}?disposition=inline`]);
    expect(el.textContent).not.toContain("Too large to play here");
    // Nothing of it is read to play it.
    expect(ctx.calls.api.filter((call) => call.includes("/content"))).toEqual(
      [],
    );
    // A download does not go through the media element's address.
    const saved: string[] = [];
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:film");
    vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
      this: HTMLAnchorElement,
    ) {
      saved.push(this.href);
    });
    const save = button(el, "Download");
    if (!save) throw new Error("no Download");
    fireEvent.click(save);
    await waitFor(() => {
      expect(saved).toEqual(["blob:film"]);
    });
    expect(ctx.calls.api).toContain(`GET ${content}`);
  });

  it("offers a download where the host has no stream address for it", async () => {
    const film = node(fileId(26), "film", {
      media_type: "video/mp4",
      size: 20 * 1024 * 1024,
    });
    const { el } = open(film, folder(film, []), () => undefined);
    await waitFor(() => {
      expect(button(el, "Download to watch")).toBeDefined();
    });
    expect(el.querySelector("video")).toBeNull();
  });

  /** Opened by its address, a saved file renders nothing on Stube's origin. */
  it.each([
    ["page.html", "text/html"],
    ["drawing.svg", "image/svg+xml"],
    ["run.js", "text/javascript"],
  ])("only downloads %s, as bytes no browser renders", async (name, type) => {
    const file = node(fileId(27), name, { media_type: type });
    const content = `GET /api/files/v1/files/${pathId(file.id)}/content`;
    const made: string[] = [];
    vi.spyOn(URL, "createObjectURL").mockImplementation((blob) => {
      made.push((blob as Blob).type);
      return "blob:saved";
    });
    vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockReturnValue();
    const { el, ctx } = open(file, {
      ...folder(file, []),
      [content]: () =>
        new Response("<script>1</script>", {
          headers: { "content-type": type },
        }),
    });
    await waitFor(() => {
      expect(button(el, "Download")).toBeDefined();
    });
    expect(el.querySelector("iframe, img, object, embed, script")).toBeNull();
    expect(ctx.calls.api).not.toContain(content);
    const save = button(el, "Download");
    if (!save) throw new Error("no Download");
    fireEvent.click(save);
    await waitFor(() => {
      expect(made).toEqual(["application/octet-stream"]);
    });
  });
});
