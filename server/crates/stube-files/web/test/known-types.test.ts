import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { type FileNode, pathId } from "../src/api.ts";
import { createPreviews } from "../src/previews.ts";
import {
  SPACES,
  fileId,
  filesContext,
  node,
  nodePath,
  problem,
} from "./fixtures.ts";

const PHOTO = node(fileId(71), "IMG_4012.HEIC", {
  media_type: "image/heic",
  size: 90 * 1024 * 1024,
  version: 3,
});
const FILM = node(fileId(72), "birthday.avi", {
  media_type: "video/x-msvideo",
});
const content = (id: string): string =>
  `GET /api/files/v1/files/${pathId(id)}/content`;
const inline = (id: string): string => `${content(id)}?disposition=inline`;
const SMALL = `GET /api/files/v1/files/${pathId(PHOTO.id)}/thumbnail?v=3`;
const PICTURE = `${SMALL}&size=large`;
const DOWNLOAD = "Download it to open it.";

const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:made");
  vi.spyOn(URL, "revokeObjectURL").mockReturnValue();
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function open(file: FileNode, api: Record<string, unknown>, guest = false) {
  const el = document.createElement("div");
  document.body.append(el);
  const ctx = filesContext({
    route: `/file/${file.id}`,
    api: { ...SPACES, [nodePath(file.id)]: file, ...api },
    ...(guest
      ? {
          session: { kind: "link" as const },
          intent: {
            kind: "open" as const,
            objects: [{ id: file.id, type: "files/file" }],
          },
        }
      : {}),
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
const says = (el: HTMLElement, words: string) =>
  waitFor(() => {
    expect(el.textContent).toContain(words);
  });
const picture = (): Response =>
  new Response("webp", { headers: { "content-type": "image/webp" } });

describe("iPhone photos", () => {
  it("an_iphone_photo_opens_as_a_picture", async () => {
    const original = vi.fn(() => new Response("original"));
    const { el, ctx } = open(PHOTO, {
      [PICTURE]: picture,
      [content(PHOTO.id)]: original,
    });

    const image = await found<HTMLImageElement>(el, "img");
    expect(image.src).toBe("blob:made");
    expect(image.alt).toBe(PHOTO.name);
    expect(ctx.calls.api).not.toContain(inline(PHOTO.id));

    // Download saves the original, never the picture made of it.
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockReturnValue();
    fireEvent.click(await found(el, "button.download"));
    await waitFor(() => {
      expect(original).toHaveBeenCalledOnce();
    });
  });

  it("the_viewer_asks_for_the_large_picture_and_the_list_does_not", async () => {
    const { el, ctx } = open(PHOTO, { [PICTURE]: picture, [SMALL]: picture });
    await found(el, "img");
    expect(ctx.calls.api).toContain(PICTURE);
    expect(ctx.calls.api).not.toContain(SMALL);

    const asked: string[] = [];
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        private readonly report: (entries: unknown[]) => void;
        constructor(report: (entries: unknown[]) => void) {
          this.report = report;
        }
        observe(target: Element): void {
          this.report([{ target, isIntersecting: true }]);
        }
        unobserve = vi.fn();
        disconnect = vi.fn();
      },
    );
    cleanup.push(() => vi.unstubAllGlobals());
    const list = createPreviews({
      ...ctx.api,
      fetch: (path) => {
        asked.push(`GET ${path}`);
        return Promise.resolve(picture());
      },
    });
    const leave = list.watch(PHOTO)(document.createElement("div"));
    cleanup.push(() => leave?.());
    await vi.waitFor(() => {
      expect(asked).toEqual([SMALL]);
    });
  });

  it("a_picture_still_being_made_is_asked_for_again", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    cleanup.push(() => vi.useRealTimers());
    const answers = [
      () =>
        new Response(null, { status: 202, headers: { "retry-after": "5" } }),
      () =>
        new Response(null, { status: 429, headers: { "retry-after": "2" } }),
      picture,
    ];
    const asked = vi.fn(() => answers.shift()?.());
    const { el } = open(PHOTO, { [PICTURE]: asked });

    await vi.waitFor(() => {
      expect(el.textContent).toContain("Preparing the picture");
    });
    // The original is there already.
    expect(el.querySelector("button.download")).not.toBeNull();
    await vi.advanceTimersByTimeAsync(4900);
    expect(asked).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(200);
    expect(asked).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(2100);
    await vi.waitFor(() => {
      expect(el.querySelector("img")).not.toBeNull();
    });
    expect(asked).toHaveBeenCalledTimes(3);
  });

  it("closing_the_photo_stops_asking", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    cleanup.push(() => vi.useRealTimers());
    const asked = vi.fn(() => new Response(null, { status: 202 }));
    const { el } = open(PHOTO, { [PICTURE]: asked });
    await vi.waitFor(() => {
      expect(el.textContent).toContain("Preparing the picture");
    });
    for (const off of cleanup.splice(1)) await off();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(asked).toHaveBeenCalledOnce();
  });

  it.each([
    [404, "urn:stube:problem:files:no-preview"],
    [507, "urn:stube:problem:insufficient-storage"],
  ])("a %i without a picture offers the download", async (status, type) => {
    const { el } = open(PHOTO, { [PICTURE]: () => problem(status, type) });
    await says(el, DOWNLOAD);
    expect(el.querySelector("img")).toBeNull();
  });

  it("without_access_there_is_no_picture", async () => {
    const { el } = open(PHOTO, {
      [PICTURE]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found here"),
    });
    await says(el, "Not found here");
    expect(el.querySelector("img, button.download")).toBeNull();
  });

  it("a_guest_downloads_a_photo_without_a_picture", async () => {
    const { el } = open(
      PHOTO,
      {
        [PICTURE]: () =>
          problem(404, "urn:stube:problem:files:no-preview", "No preview"),
      },
      true,
    );
    await says(el, DOWNLOAD);
    expect(el.querySelector("img")).toBeNull();
    expect(el.querySelector("button.download")).not.toBeNull();
  });
});

describe("Text files", () => {
  const text = (name: string, media_type: string, source: string) => {
    const file = node(fileId(73), name, { media_type });
    return open(file, { [inline(file.id)]: () => new Response(source) });
  };

  it("a_csv_with_a_spreadsheet_type_opens_as_text", async () => {
    const { el } = text("budget.CSV", "application/vnd.ms-excel", "Rent 950");
    expect((await found(el, "pre")).textContent).toBe("Rent 950");
  });

  it("a_typescript_file_is_no_video", async () => {
    const { el } = text("main.ts", "video/mp2t", "let a = 1;");
    expect((await found(el, "pre")).textContent).toBe("let a = 1;");
    expect(el.querySelector("video")).toBeNull();
  });

  it.each([
    ["export", "text/csv; charset=utf-8"],
    ["answer", "application/json"],
    ["school", "text/calendar"],
    ["grandma", "text/vcard"],
    ["server.log", "application/octet-stream"],
    ["compose.yaml", "application/octet-stream"],
    [".env", "application/octet-stream"],
  ])("%s of type %s opens as text", async (name, type) => {
    const { el } = text(name, type, "as typed");
    expect((await found(el, "pre")).textContent).toBe("as typed");
  });

  it("markup_in_json_is_shown_as_typed", async () => {
    const source =
      '{"a":"<script>window.pwned=1</script><img src=x onerror=window.pwned=1>"}';
    const { el } = text("page.json", "application/json", source);
    const shown = await found(el, "pre");
    expect(shown.textContent).toBe(source);
    // Only the pieces of lines, which hold text and nothing else.
    expect(shown.querySelectorAll(":not(pre > span)")).toHaveLength(0);
    expect(Reflect.get(window, "pwned")).toBeUndefined();
  });

  it.each([
    ["logo.svg", "image/svg+xml"],
    ["page.html", "text/html"],
    ["page.xhtml", "application/xhtml+xml"],
  ])("svg_and_html_stay_downloads: %s", async (name, type) => {
    const { el, ctx } = text(name, type, "<script>1</script>");
    await says(el, DOWNLOAD);
    expect(el.querySelector("pre, iframe, img")).toBeNull();
    expect(ctx.calls.api).not.toContain(inline(fileId(73)));
  });

  it("a file over 1 MiB is not read", async () => {
    const big = node(fileId(73), "all.csv", { size: 1024 * 1024 + 1 });
    const { el, ctx } = open(big, {});
    await says(el, DOWNLOAD);
    expect(ctx.calls.api).not.toContain(inline(big.id));
  });

  it("without_access_no_text_is_shown", async () => {
    const file = node(fileId(73), "budget.csv");
    const { el } = open(file, {
      [inline(file.id)]: () =>
        problem(404, "urn:stube:problem:not-found", "Not found here"),
    });
    await says(el, "Not found here");
    expect(el.querySelector("pre")).toBeNull();
  });

  it("a guest still downloads a table", async () => {
    const file = node(fileId(73), "budget.csv", { media_type: "text/csv" });
    const { el, ctx } = open(file, {}, true);
    await says(el, DOWNLOAD);
    expect(ctx.calls.api).not.toContain(inline(file.id));
  });
});

describe("Recordings", () => {
  const PROBE = inline(FILM.id);
  /** `code` as in `MediaError`: 2 network, 3 decode, 4 source not supported. */
  const fail = (video: HTMLVideoElement, code: number) => {
    Object.defineProperty(video, "error", { value: { code } });
    fireEvent.error(video);
  };

  it("a_member_plays_a_film_of_a_mounted_folder_and_a_guest_does_not", async () => {
    const film = { ...FILM, origin: "external" as const };
    const { el } = open(film, {});
    const video = await found<HTMLVideoElement>(el, "video");
    // Played from its address, so the browser asks for the parts it needs.
    expect(video.src).toContain(
      `${pathId(film.id)}/content?disposition=inline`,
    );

    const guest = open(film, {}, true);
    await says(guest.el, "Can't be downloaded from this link");
    expect(guest.el.querySelector("video")).toBeNull();
  });

  it.each([
    { code: 3, probed: false },
    { code: 4, probed: true },
  ])(
    "an_undecodable_film_offers_the_download ($code)",
    async ({ code, probed }) => {
      const { el, ctx } = open(FILM, {
        [PROBE]: () => new Response("R", { status: 206 }),
      });
      fail(await found<HTMLVideoElement>(el, "video"), code);
      await says(
        el,
        "This browser can't play this file. Download it to open it.",
      );
      expect(el.querySelector("button.retry-preview, video")).toBeNull();
      expect(el.querySelector("button.download")).not.toBeNull();
      expect(ctx.calls.api.includes(PROBE)).toBe(probed);
    },
  );

  it.each([{ guest: false }, { guest: true }])(
    "a_film_without_its_picture_says_so_and_keeps_its_sound (guest: $guest)",
    async ({ guest }) => {
      const { el } = open(FILM, { [PROBE]: () => new Response("RIFF") }, guest);
      const video = await found<HTMLVideoElement>(el, "video");
      const size = (width: number) => {
        Object.defineProperty(video, "videoWidth", {
          value: width,
          configurable: true,
        });
      };
      const message =
        "This browser can only play the sound of this video. Download it to watch it.";
      size(0);
      fireEvent.loadedMetadata(video);
      await says(el, message);
      expect(el.querySelector("video")).toBe(video);
      expect(el.querySelector("button.download")).not.toBeNull();

      size(1280);
      fireEvent(video, new Event("resize"));
      await vi.waitFor(() => {
        expect(el.textContent).not.toContain(message);
      });
    },
  );

  it.each([
    { code: 2, answer: () => new Response("R", { status: 206 }) },
    {
      code: 4,
      answer: () => {
        throw new TypeError("Failed to fetch");
      },
    },
    { code: 4, answer: () => problem(503, "about:blank") },
  ])("a_lost_connection_offers_a_retry ($code)", async ({ code, answer }) => {
    const { el } = open(FILM, { [PROBE]: answer });
    fail(await found<HTMLVideoElement>(el, "video"), code);
    await found(el, "button.retry-preview");
    expect(el.textContent).not.toContain("can't play");
  });
});
