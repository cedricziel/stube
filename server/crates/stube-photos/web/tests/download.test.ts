import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import type { ApiAccess } from "@stube/sdk";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { albumPath } from "../src/albums.ts";
import { comingText, sizeText } from "../src/download.ts";
import DownloadButton from "../src/DownloadButton.svelte";
import type { TimelineAsset } from "../src/timeline.ts";
import {
  album,
  asset,
  detailOf,
  json,
  open,
  photo,
  problem,
} from "./albums-helpers.ts";

const made = (extra: Record<string, unknown> = {}) => ({
  download: "/api/photos/v1/downloads/tok-1",
  name: "Photos 2026-12-26.zip",
  items: 223,
  bytes: 1_800_000_000,
  ...extra,
});

/** What the page handed the browser through a link click, instead of a navigation. */
let links: { href: string | null; download: string }[];
let saved: string[];

beforeEach(() => {
  links = [];
  saved = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (
    this: HTMLAnchorElement,
  ) {
    if (this.href.startsWith("blob:")) saved.push(this.download);
    else
      links.push({ href: this.getAttribute("href"), download: this.download });
  });
  URL.createObjectURL = () => "blob:photos-test";
  URL.revokeObjectURL = () => undefined;
});
afterEach(() => {
  vi.restoreAllMocks();
});

const ids = (count: number): string[] =>
  Array.from({ length: count }, (_, n) => asset(n + 1));

/** One loaded photo, selected alone: the case that goes as the file itself. */
const alone = (extra: Partial<TimelineAsset> = {}) => ({
  assets: ids(1),
  file: photo(1, extra) as unknown as TimelineAsset,
});

interface Calls {
  readonly requests: { method: string; path: string; body: unknown }[];
}

/** An API that answers `POST /downloads` with `answers` in turn and files with their own bytes. */
function fake(
  answers: Response[] = [json(made(), { status: 201 })],
  clip: () => Response = () =>
    new Response("clip", { headers: { "content-type": "video/quicktime" } }),
): ApiAccess & Calls {
  const requests: Calls["requests"] = [];
  let post = 0;
  return {
    requests,
    mediaUrl: (path: string) => path,
    fetch: (path: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      requests.push({
        method,
        path,
        body:
          typeof init?.body === "string" ? JSON.parse(init.body) : undefined,
      });
      if (path === "/api/photos/v1/downloads") {
        const next =
          answers[Math.min(post, answers.length - 1)] ??
          json(made(), { status: 201 });
        post += 1;
        return Promise.resolve(next.clone());
      }
      if (path.endsWith("/motion")) return Promise.resolve(clip());
      return Promise.resolve(
        new Response("still", {
          headers: {
            "content-disposition": 'attachment; filename="IMG_1.heic"',
          },
        }),
      );
    },
  };
}

const signal = new AbortController().signal;
const press = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));

describe("Download", () => {
  it("downloads_a_selection_as_one_zip", async () => {
    const api = fake();
    const target = { assets: ids(2) };
    render(DownloadButton, { props: { api, signal, target } });

    await press("Download");

    await waitFor(() => {
      expect(links).toEqual([{ href: made().download, download: made().name }]);
    });
    expect(api.requests).toEqual([
      {
        method: "POST",
        path: "/api/photos/v1/downloads",
        body: { assets: [asset(1), asset(2)] },
      },
    ]);
  });

  it("downloads_an_album_as_one_zip", async () => {
    const api = fake([json(made({ name: "Summer.zip" }), { status: 201 })]);
    render(DownloadButton, {
      props: { api, signal, target: { album: album(3).id } },
    });

    await press("Download");

    await waitFor(() => {
      expect(links).toEqual([
        { href: made().download, download: "Summer.zip" },
      ]);
    });
    expect(api.requests[0]?.body).toEqual({ album: album(3).id });
  });

  it("says_what_is_coming", async () => {
    render(DownloadButton, {
      props: { api: fake(), signal, target: { assets: ids(2) }, locale: "en" },
    });

    await press("Download");

    expect(
      await screen.findByText(/Downloading 223 items, about 1\.8 GB\./),
    ).not.toBeNull();
    expect(screen.getByText(/Downloading 223/).getAttribute("aria-live")).toBe(
      "polite",
    );
    expect(
      screen.getByRole("button", { name: "Didn't start? Try again" }),
    ).not.toBeNull();
    expect(comingText(1, 1_500, "en")).toBe("1 item, about 1.5\u00a0kB");
    expect(sizeText(999_960_000, "en")).toBe("1\u00a0GB");
  });

  it("one_photo_downloads_itself", async () => {
    const api = fake();
    render(DownloadButton, { props: { api, signal, target: alone() } });

    await press("Download");

    await waitFor(() => {
      expect(saved).toEqual(["IMG_1.heic"]);
    });
    expect(api.requests.map((request) => request.path)).toEqual([
      expect.stringMatching(/\/original\?/),
    ]);
    expect(links).toEqual([]);
  });

  it("the_selection_decides_not_what_is_loaded", async () => {
    const api = fake();
    // Three are selected, one of them is loaded: all three go, as a ZIP.
    render(DownloadButton, {
      props: {
        api,
        signal,
        target: { assets: ids(3), file: photo(1) as unknown as TimelineAsset },
      },
    });

    await press("Download");

    await waitFor(() => {
      expect(links).toHaveLength(1);
    });
    expect(api.requests).toEqual([
      {
        method: "POST",
        path: "/api/photos/v1/downloads",
        body: { assets: ids(3) },
      },
    ]);
    expect(saved).toEqual([]);
  });

  it("one_selected_photo_that_is_not_loaded_goes_as_a_zip", async () => {
    const api = fake();
    render(DownloadButton, {
      props: { api, signal, target: { assets: ids(1) } },
    });

    await press("Download");

    await waitFor(() => {
      expect(links).toHaveLength(1);
    });
    expect(api.requests[0]?.body).toEqual({ assets: ids(1) });
    expect(saved).toEqual([]);
  });

  it("one_live_photo_downloads_as_today", async () => {
    const api = fake();
    render(DownloadButton, {
      props: { api, signal, target: alone({ has_motion: true }) },
    });

    await press("Download");

    await waitFor(() => {
      expect(saved).toEqual(["IMG_1.heic", "IMG_1.mov"]);
    });
    expect(api.requests.map((request) => request.path)).toEqual([
      expect.stringMatching(/\/original\?/),
      expect.stringMatching(/\/motion$/),
    ]);
    expect(
      api.requests.some(
        (request) => request.path === "/api/photos/v1/downloads",
      ),
    ).toBe(false);
  });

  it("a_live_photo_whose_clip_is_gone_still_downloads", async () => {
    const api = fake(undefined, () => new Response(null, { status: 404 }));
    render(DownloadButton, {
      props: { api, signal, target: alone({ has_motion: true }) },
    });

    await press("Download");

    expect(await screen.findByText(/without the motion clip/)).not.toBeNull();
    expect(saved).toEqual(["IMG_1.heic"]);
  });

  it("says_there_is_nothing_when_the_plan_is_empty", async () => {
    const api = fake([json(made({ items: 0, bytes: 0 }), { status: 201 })]);
    render(DownloadButton, {
      props: { api, signal, target: { album: album(1).id } },
    });

    await press("Download");

    expect(
      await screen.findByText("There is nothing to download."),
    ).not.toBeNull();
    expect(links).toEqual([]);
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("asks_again_when_the_address_is_gone", async () => {
    const api = fake([
      json(made(), { status: 201 }),
      json(made({ download: "/api/photos/v1/downloads/tok-2" }), {
        status: 201,
      }),
    ]);
    render(DownloadButton, {
      props: { api, signal, target: { assets: ids(2) } },
    });
    await press("Download");
    await screen.findByText(/Downloading/);

    await press("Didn't start? Try again");

    await waitFor(() => {
      expect(links.map((link) => link.href)).toEqual([
        "/api/photos/v1/downloads/tok-1",
        "/api/photos/v1/downloads/tok-2",
      ]);
    });
    expect(
      api.requests.filter((request) => request.method === "POST"),
    ).toHaveLength(2);
  });

  it("says_try_again_when_it_could_not_be_made", async () => {
    const api = fake([
      problem("Not found", 404, "urn:stube:problem:not-found"),
      json(made(), { status: 201 }),
    ]);
    render(DownloadButton, {
      props: { api, signal, target: { album: album(1).id } },
    });

    await press("Download");
    expect(
      await screen.findByText("That is no longer available."),
    ).not.toBeNull();
    expect(links).toEqual([]);
    await press("Try again");

    await waitFor(() => {
      expect(links).toHaveLength(1);
    });
  });

  it("says_it_could_not_start_for_any_other_failure", async () => {
    render(DownloadButton, {
      props: {
        api: fake([problem("Boom", 500)]),
        signal,
        target: { assets: ids(2) },
      },
    });

    await press("Download");

    expect(
      await screen.findByText("The download couldn't start."),
    ).not.toBeNull();
    expect(screen.getByRole("button", { name: "Try again" })).not.toBeNull();
  });

  it("a_note_does_not_outlive_its_selection", async () => {
    const view = render(DownloadButton, {
      props: { api: fake(), signal, target: { assets: ids(2) } },
    });
    await press("Download");
    await screen.findByText(/Downloading/);

    await view.rerender({ target: { assets: ids(3) } });

    expect(screen.queryByText(/Downloading/)).toBeNull();
  });
});

const photosIn = (count: number) => () =>
  json({
    items: Array.from({ length: count }, (_, n) => photo(n + 1)),
    next_cursor: null,
  });

describe("Download on the album screen", () => {
  it("an_album_offers_download_and_asks_for_that_album", async () => {
    const requests: { path: string; body: unknown }[] = [];
    open(albumPath(album(1).id), {
      detail: () => json(detailOf(1)),
      assets: photosIn(2),
      other: (url, init) => {
        if (url.pathname !== "/api/photos/v1/downloads") return undefined;
        requests.push({
          path: url.pathname,
          body: JSON.parse(typeof init?.body === "string" ? init.body : "null"),
        });
        return json(made(), { status: 201 });
      },
    });
    await screen.findByRole("heading", { level: 1, name: "Album 1" });

    await fireEvent.click(
      await screen.findByRole("button", { name: "Download album" }),
    );

    await waitFor(() => {
      expect(links).toHaveLength(1);
    });
    expect(requests).toEqual([
      { path: "/api/photos/v1/downloads", body: { album: album(1).id } },
    ]);
  });

  it("a_shared_viewer_may_download_too", async () => {
    open(albumPath(album(1).id), {
      detail: () => json(detailOf(1, { role: "viewer" })),
      assets: photosIn(1),
    });
    await screen.findByRole("heading", { level: 1, name: "Album 1" });

    expect(
      await screen.findByRole("button", { name: "Download album" }),
    ).not.toBeNull();
  });

  it("an_album_that_shows_no_photos_offers_no_download", async () => {
    open(albumPath(album(1).id), {
      detail: () => json(detailOf(1)),
      assets: photosIn(0),
    });
    await screen.findByRole("heading", { level: 1, name: "Album 1" });
    await screen.findByText("Photos added to it show up here.");

    await vi.dynamicImportSettled();
    expect(screen.queryByRole("button", { name: "Download album" })).toBeNull();
  });

  it("the_hub_offers_no_download_for_an_album", async () => {
    open(albumPath(album(1).id), {
      hub: true,
      detail: () => json(detailOf(1)),
      assets: photosIn(2),
    });
    await screen.findByRole("heading", { level: 1, name: "Album 1" });
    await screen.findByRole("button", { name: /Edit/ });

    await vi.dynamicImportSettled();
    expect(screen.queryByRole("button", { name: "Download album" })).toBeNull();
  });
});

const twoInJuly = (url: URL) =>
  url.pathname.endsWith("/2026-07")
    ? json(
        { items: [photo(1), photo(2)] },
        { headers: { "content-type": "application/json", etag: '"c"' } },
      )
    : undefined;

async function selectJuly(): Promise<HTMLElement> {
  await fireEvent.click(await screen.findByRole("button", { name: "Select" }));
  await fireEvent.click(
    await screen.findByRole("button", { name: /^Select .*2026/ }),
  );
  return screen.findByRole("toolbar", { name: "Selection" });
}

describe("Download on the timeline", () => {
  it("a_selection_offers_download", async () => {
    open("/", { timeline: twoInJuly });

    const bar = await selectJuly();

    expect(
      await within(bar).findByRole("button", { name: "Download" }),
    ).not.toBeNull();
  });

  it("a_selection_asks_for_the_photos_it_holds", async () => {
    const requests: unknown[] = [];
    open("/", {
      timeline: twoInJuly,
      other: (url, init) => {
        if (url.pathname !== "/api/photos/v1/downloads") return undefined;
        requests.push(
          JSON.parse(typeof init?.body === "string" ? init.body : "null"),
        );
        return json(made(), { status: 201 });
      },
    });
    const bar = await selectJuly();

    await fireEvent.click(
      await within(bar).findByRole("button", { name: "Download" }),
    );

    await waitFor(() => {
      expect(links).toHaveLength(1);
    });
    expect(requests).toEqual([{ assets: [asset(1), asset(2)] }]);
  });

  it("the_hub_offers_no_download_for_a_selection", async () => {
    open("/", { hub: true, timeline: twoInJuly });

    const bar = await selectJuly();

    await vi.dynamicImportSettled();
    expect(within(bar).queryByRole("button", { name: "Download" })).toBeNull();
  });
});
