import { photoLabel } from "./albums-helpers.ts";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
  type MockInstance,
} from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import type { CollectionEvent } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../src/index.ts";
import { polyfillDialog } from "./dialog-polyfill.ts";
import {
  pageStatus,
  recordStatus,
  viewerStatus,
  viewerStatusText,
} from "./status.ts";

const assetId = (n: number) =>
  `00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;

const asset = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:asset:${assetId(n)}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: "AQID",
  thumb_v: "v1",
  ...extra,
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

const mounted: (() => void)[] = [];

beforeAll(() => {
  polyfillDialog();
});

afterEach(() => {
  Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  Reflect.deleteProperty(HTMLElement.prototype, "clientHeight");
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

/** jsdom has no layout: a line of text has its usual height, all else fills the window. */
function heightOf(this: HTMLElement): number {
  return this.closest(".lines") ? 22 : 600;
}

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}

const gone = () => new Response(null, { status: 404 });

const monthOf = (item: Record<string, unknown>): string =>
  String(item["taken_local"]).slice(0, 7);

const bodyOf = (init?: RequestInit): string =>
  typeof init?.body === "string" ? init.body : "";

function open(
  initial: readonly Record<string, unknown>[],
  details: (id: string) => Response | Promise<Response> = gone,
  session: { kind: "user" | "link" } = { kind: "user" },
  route = "/",
) {
  let items = initial;
  /** Whether month items carry the caller's `archived` flag, as a server with it does. */
  let listsArchived = true;
  /** What the server lists for `view`: the timeline leaves archived assets out, as the server does. */
  const listed = (url: URL) => {
    const view = url.searchParams.get("view");
    const wanted = url.searchParams.get("kind");
    const ofKind = (own: readonly Record<string, unknown>[]) =>
      wanted ? own.filter((item) => item["kind"] === wanted) : own;
    if (view === "favourites")
      return ofKind(items.filter((item) => item["favourite"] === true));
    if (view === "archive")
      return ofKind(items.filter((item) => item["archived"] === true));
    return ofKind(items.filter((item) => item["archived"] !== true));
  };
  /** The items as the month answer shows them. */
  const shownItems = (own: readonly Record<string, unknown>[]) =>
    own.map((item) => {
      const { archived, ...rest } = item;
      return listsArchived ? { ...rest, archived: archived === true } : rest;
    });
  let month: (() => Response | Promise<Response>) | undefined;
  let list: (() => Response | Promise<Response>) | undefined;
  let monthKey = "2026-07";
  const listeners: ((event: CollectionEvent) => void)[] = [];
  for (const name of ["clientWidth", "clientHeight"] as const) {
    Object.defineProperty(HTMLElement.prototype, name, {
      configurable: true,
      get: name === "clientWidth" ? () => 960 : heightOf,
    });
  }
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    session,
    route,
  });
  ctx.events.subscribe = (_collections, listener) => {
    listeners.push(listener);
    return () => undefined;
  };
  let original: (init?: RequestInit) => Response | Promise<Response> = () =>
    new Response("original-bytes", {
      headers: { "content-disposition": 'attachment; filename="IMG_0001.jpg"' },
    });
  let motionAnswer: (init?: RequestInit) => Response | Promise<Response> = () =>
    new Response("clip-bytes", {
      headers: { "content-type": "video/quicktime" },
    });
  let state: (init?: RequestInit) => Response | Promise<Response> = (init) => {
    const body = JSON.parse(bodyOf(init)) as {
      assets: string[];
      favourite?: boolean;
      archived?: boolean;
    };
    // A write that succeeds is what the next read sees, as on the server.
    items = items.map((item) =>
      body.assets.includes(String(item["id"]))
        ? {
            ...item,
            ...(body.favourite !== undefined
              ? { favourite: body.favourite }
              : {}),
            ...(body.archived !== undefined ? { archived: body.archived } : {}),
          }
        : item,
    );
    return json(
      { results: body.assets.map((id) => ({ id, status: "updated" })) },
      '"s"',
    );
  };
  const writes: {
    body: Record<string, unknown>;
    init: RequestInit | undefined;
  }[] = [];
  ctx.api.fetch = (path, init) => {
    const url = new URL(path, "http://stube.test");
    const { pathname } = url;
    // The same key format as the SDK's own fake, so `ctx.calls.api` sees every request.
    ctx.calls.api.push(
      `${(init?.method ?? "GET").toUpperCase()} ${pathname}${url.search}`,
    );
    if (pathname === "/api/photos/v1/assets/state") {
      writes.push({
        body: JSON.parse(bodyOf(init)) as Record<string, unknown>,
        init,
      });
      return Promise.resolve(state(init));
    }
    if (/^\/api\/photos\/v1\/assets\/[^/]+\/original$/.test(pathname))
      return Promise.resolve(original(init));
    if (/^\/api\/photos\/v1\/assets\/[^/]+\/motion$/.test(pathname))
      return Promise.resolve(motionAnswer(init));
    if (pathname === "/api/photos/v1/timeline/buckets" && list) {
      const answer = list;
      list = undefined;
      return Promise.resolve(answer());
    }
    if (pathname === "/api/photos/v1/timeline/buckets") {
      const shown = listed(url);
      const keys = [...new Set(shown.map(monthOf))].sort().reverse();
      const buckets = keys.map((key) => {
        const own = shown.filter((item) => monthOf(item) === key);
        const flagged = own.filter((item) => item["favourite"] === true).length;
        const archived = own.filter((item) => item["archived"] === true).length;
        return {
          key,
          count: own.length,
          etag: `"b${String(own.length)}-${String(flagged)}-${String(archived)}"`,
        };
      });
      return Promise.resolve(
        json({ buckets }, `"list${JSON.stringify(buckets)}"`),
      );
    }
    const monthPath =
      /^\/api\/photos\/v1\/timeline\/buckets\/(\d{4}-\d{2})$/.exec(pathname);
    if (monthPath?.[1]) {
      const own = listed(url).filter((item) => monthOf(item) === monthPath[1]);
      const answer = monthPath[1] === monthKey ? month?.() : undefined;
      return Promise.resolve(
        answer ??
          json(
            { items: shownItems(own) },
            `"c${String(JSON.stringify(own).length)}"`,
          ),
      );
    }
    const detail = /^\/api\/photos\/v1\/assets\/([^/]+)$/.exec(pathname);
    return Promise.resolve(detail?.[1] ? details(detail[1]) : gone());
  };
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  const answerOnce = (
    answer: () => Response | Promise<Response>,
    key = "2026-07",
  ) => {
    monthKey = key;
    month = () => {
      month = undefined;
      return answer();
    };
  };
  return {
    ctx,
    /** Every `POST .../assets/state` the module sent. */
    writes,
    /** Answers `POST .../assets/state` with `answer` from now on. */
    answerState(answer: (init?: RequestInit) => Response | Promise<Response>) {
      state = answer;
    },
    /** Answers `GET .../motion` with `answer` from now on. */
    answerMotion(answer: (init?: RequestInit) => Response | Promise<Response>) {
      motionAnswer = answer;
    },
    /** Answers `GET .../original` with `answer` from now on. */
    answerOriginal(
      answer: (init?: RequestInit) => Response | Promise<Response>,
    ) {
      original = answer;
    },
    emit() {
      listeners[0]?.({
        kind: "changed",
        changed: { "photos/asset": { changed: "updated" } },
      });
    },
    /** Whether month items carry `archived` from now on; a server without #553 does not. */
    listArchived(on: boolean) {
      listsArchived = on;
    },
    /** Changes what the next read lists, without telling the module. */
    setItems(next: readonly Record<string, unknown>[]) {
      items = next;
    },
    replaceItems(next: readonly Record<string, unknown>[]) {
      items = next;
      this.emit();
    },
    /** Holds the next bucket list request until the returned function answers it. */
    holdList() {
      let answer!: (response: Response) => void;
      const held = new Promise<Response>((resolve) => {
        answer = resolve;
      });
      list = () => held;
      return answer;
    },
    /** Holds the next month request until the returned function answers it. */
    hold(key = "2026-07") {
      let answer!: (response: Response) => void;
      const held = new Promise<Response>((resolve) => {
        answer = resolve;
      });
      answerOnce(() => held, key);
      return answer;
    },
    failNext(status: number, key = "2026-07", type = "about:blank") {
      const problem = { type, title: "Gone", status };
      answerOnce(
        () =>
          new Response(JSON.stringify(problem), {
            status,
            headers: { "content-type": "application/problem+json" },
          }),
        key,
      );
    },
    /** Fails every request for the month from now on, as a server that stays down. */
    failAlways(status: number, key: string, type = "about:blank") {
      const problem = { type, title: "Gone", status };
      monthKey = key;
      month = () =>
        new Response(JSON.stringify(problem), {
          status,
          headers: { "content-type": "application/problem+json" },
        });
    },
    /** Answers the next month request with a network failure instead of a response. */
    rejectNext(key = "2026-07") {
      answerOnce(() => Promise.reject(new TypeError("Failed to fetch")), key);
    },
  };
}

function expectActiveDescendantRendered(listbox: HTMLElement) {
  const id = listbox.getAttribute("aria-activedescendant");
  expect(id).not.toBeNull();
  expect(document.getElementById(id ?? "")).not.toBeNull();
}

const monthLoaded = () =>
  document
    .querySelector('[data-month-key="2026-07"]')
    ?.getAttribute("data-loaded") === "true";

async function tiles() {
  const listbox = await screen.findByRole("listbox", {
    name: "Photo timeline",
  });
  await waitFor(() => {
    expect(listbox.querySelectorAll('[role="option"]').length).toBeGreaterThan(
      0,
    );
  });
  return {
    listbox,
    options: [...listbox.querySelectorAll<HTMLElement>('[role="option"]')],
  };
}

const three = () => [asset(1), asset(2), asset(3)];

const sidebar = () =>
  screen.getByRole("navigation", { name: "Photos sections" });
/** A view's control is its row in the sidebar. */
const place = (name: string) => within(sidebar()).getByRole("button", { name });
const chosen = (name: string) => place(name).getAttribute("aria-current");
/** A control of the page, not the sidebar's row of the same name. */
const action = (name: string) =>
  screen
    .queryAllByRole("button", { name })
    .find((button) => !button.closest("nav")) ?? null;

describe("Photos preview viewer", () => {
  it("click_opens_preview_of_tile", async () => {
    open(three());
    const { options } = await tiles();

    await fireEvent.click(present(options[1]));

    const dialog = await screen.findByRole("dialog");
    const image = present(
      dialog.querySelector<HTMLImageElement>("img.preview"),
    );
    expect(image.getAttribute("src")).toContain(
      `/assets/${assetId(2)}/thumbnail/preview?v=v1`,
    );
    expect(dialog.textContent).toContain("2 of 3 loaded");
    expect(dialog.textContent).toContain(photoLabel("2026-07-12T10:00:02"));
  });

  it("enter_opens_active_tile", async () => {
    open(three());
    const { listbox } = await tiles();
    listbox.focus();

    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    expect(listbox.getAttribute("aria-activedescendant")).toBe(
      `asset-${assetId(1)}`,
    );
    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    await fireEvent.keyDown(listbox, { key: "Enter" });

    const dialog = await screen.findByRole("dialog");
    expect(
      present(dialog.querySelector("img.preview")).getAttribute("src"),
    ).toContain(`/assets/${assetId(2)}/thumbnail/preview`);
  });

  it("enter_before_any_arrow_opens_the_first_photo", async () => {
    open(three());
    const { listbox } = await tiles();
    listbox.focus();

    await fireEvent.keyDown(listbox, { key: "Enter" });

    const dialog = await screen.findByRole("dialog");
    expect(
      present(dialog.querySelector("img.preview")).getAttribute("src"),
    ).toContain(`/assets/${assetId(1)}/thumbnail/preview`);
  });

  it("a_link_before_the_controls_leads_to_the_photos", async () => {
    open(three());
    const { listbox } = await tiles();
    const skip = screen.getByRole("button", { name: "Skip to photos" });
    expect(
      listbox.closest("main")?.querySelector("button, input, [tabindex='0']"),
    ).toBe(skip);

    await fireEvent.click(skip);

    expect(document.activeElement).toBe(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).toBe(
      `asset-${assetId(1)}`,
    );
  });

  it("preview_arrows_and_escape_restore_focus", async () => {
    open(three());
    const { listbox } = await tiles();
    listbox.focus();
    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    await fireEvent.keyDown(listbox, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    expect(
      screen
        .getByRole("button", { name: "Previous photo" })
        .getAttribute("aria-disabled"),
    ).toBe("true");

    await fireEvent.keyDown(dialog, { key: "ArrowRight" });
    await fireEvent.keyDown(dialog, { key: "ArrowRight" });
    expect(dialog.textContent).toContain("3 of 3 loaded");
    expect(
      screen
        .getByRole("button", { name: "Next photo" })
        .getAttribute("aria-disabled"),
    ).toBe("true");
    await fireEvent.keyDown(dialog, { key: "Escape" });

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).toBe(
      `asset-${assetId(3)}`,
    );
    expect(
      document.getElementById(`asset-${assetId(3)}`)?.getAttribute("role"),
    ).toBe("option");
  });

  it("unavailable_preview_shows_message", async () => {
    open(three());
    const { options } = await tiles();
    await fireEvent.click(present(options[0]));
    const dialog = await screen.findByRole("dialog");

    await fireEvent.error(present(dialog.querySelector("img.preview")));

    await waitFor(() => {
      expect(dialog.textContent).toContain("Preview unavailable");
    });
    expect(dialog.querySelector("img.preview")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    expect(dialog.textContent).toContain("2 of 3 loaded");
    expect(dialog.textContent).not.toContain("Preview unavailable");
    expect(dialog.querySelector("img.preview")).not.toBeNull();
  });

  describe("video playback", () => {
    const videos = () => [
      asset(1, { kind: "video", duration_ms: 62_000 }),
      asset(2, { kind: "video", duration_ms: 5_000 }),
      asset(3),
    ];

    async function openVideo(n = 1) {
      const { options } = await tiles();
      await fireEvent.click(present(options[n - 1]));
      const dialog = await screen.findByRole("dialog");
      return { dialog, video: dialog.querySelector("video") };
    }

    it("video_plays_from_original_with_poster", async () => {
      open(videos());

      const { dialog, video } = await openVideo();

      const player = present(video);
      expect(player.hasAttribute("controls")).toBe(true);
      expect(player.getAttribute("preload")).toBe("metadata");
      expect(player.hasAttribute("playsinline")).toBe(true);
      expect(player.hasAttribute("autoplay")).toBe(false);
      expect(player.hasAttribute("loop")).toBe(false);
      expect(player.getAttribute("poster")).toContain(
        `/assets/${assetId(1)}/thumbnail/preview`,
      );
      expect(player.getAttribute("src")).toContain(
        `/assets/${assetId(1)}/original`,
      );
      expect(player.getAttribute("aria-label")).toBe(
        photoLabel("2026-07-12T10:00:01", "video"),
      );
      expect(dialog.querySelector(".badge")).toBeNull();
      expect(dialog.querySelector("img.preview")).toBeNull();
    });

    it("arrow_keys_seek_instead_of_navigating_while_video_focused", async () => {
      open(videos());
      const { dialog, video } = await openVideo();
      const player = present(video);

      await fireEvent.keyDown(player, { key: "ArrowRight" });
      expect(dialog.textContent).toContain("1 of 3 loaded");
      await fireEvent.keyDown(player, { key: "ArrowLeft" });
      expect(dialog.textContent).toContain("1 of 3 loaded");

      await fireEvent.keyDown(
        screen.getByRole("button", { name: "Next photo" }),
        {
          key: "ArrowRight",
        },
      );
      expect(dialog.textContent).toContain("2 of 3 loaded");
    });

    it("navigation_and_close_release_the_video", async () => {
      const pause = vi
        .spyOn(HTMLMediaElement.prototype, "pause")
        .mockImplementation(() => undefined);
      const load = vi
        .spyOn(HTMLMediaElement.prototype, "load")
        .mockImplementation(() => undefined);
      try {
        open(videos());
        const { dialog, video } = await openVideo();
        const first = present(video);

        await fireEvent.click(
          screen.getByRole("button", { name: "Next photo" }),
        );

        expect(pause.mock.contexts).toContain(first);
        expect(load).toHaveBeenCalled();
        expect(first.hasAttribute("src")).toBe(false);
        const second = present(dialog.querySelector("video"));
        expect(second).not.toBe(first);
        expect(second.getAttribute("src")).toContain(
          `/assets/${assetId(2)}/original`,
        );
        pause.mockClear();

        await fireEvent.click(screen.getByRole("button", { name: "Close" }));

        await waitFor(() => {
          expect(screen.queryByRole("dialog")).toBeNull();
        });
        expect(pause.mock.contexts).toContain(second);
        expect(second.hasAttribute("src")).toBe(false);
        expect(document.querySelector("video")).toBeNull();
      } finally {
        pause.mockRestore();
        load.mockRestore();
      }
    });

    it("unplayable_video_falls_back_to_poster", async () => {
      open(videos());
      const { dialog, video } = await openVideo();

      await fireEvent.error(present(video));

      await waitFor(() => {
        expect(dialog.textContent).toContain("This video can't be played here");
      });
      expect(viewerStatus().textContent).toBe(
        "This video can't be played here",
      );
      expect(dialog.querySelector("video")).toBeNull();
      expect(
        present(dialog.querySelector("img.preview")).getAttribute("src"),
      ).toContain("/thumbnail/preview");
      expect(dialog.textContent).toContain("Video");
      expect(dialog.textContent).toContain("1:02");
      expect(dialog.querySelector("a")).toBeNull();
      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
      expect(dialog.textContent).toContain("2 of 3 loaded");
      expect(dialog.textContent).not.toContain("can't be played");
      expect(dialog.querySelector("video")).not.toBeNull();
    });

    it("unplayable_video_keeps_focus_in_dialog", async () => {
      open(videos());
      const { dialog, video } = await openVideo();
      const player = present(video);
      player.focus();
      expect(document.activeElement).toBe(player);

      await fireEvent.error(player);

      // Focus moves to the dialog itself, whose next Tab and arrow keys still work.
      await waitFor(() => {
        expect(dialog.querySelector("video")).toBeNull();
      });
      expect(document.activeElement).toBe(dialog);
    });

    it("unplayable_video_with_failed_poster_says_preview_unavailable", async () => {
      open(videos());
      const { dialog, video } = await openVideo();
      await fireEvent.error(present(video));
      await fireEvent.error(
        present(
          await waitFor(() => present(dialog.querySelector("img.preview"))),
        ),
      );

      await waitFor(() => {
        expect(dialog.textContent).toContain("Preview unavailable");
      });
    });
  });

  describe("photo zoom", () => {
    async function openPhoto(n = 1) {
      const { options } = await tiles();
      await fireEvent.click(present(options[n - 1]));
      const dialog = await screen.findByRole("dialog");
      return {
        dialog,
        zoom: () => screen.getByRole("button", { name: "Zoom" }),
      };
    }
    const originals = (dialog: HTMLElement) => [
      ...dialog.querySelectorAll<HTMLImageElement>("img.original"),
    ];
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));

    it("zoom_requests_original_only_on_demand", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      expect(dialog.querySelector('img[src*="/original"]')).toBeNull();
      expect(zoom().getAttribute("aria-pressed")).toBe("false");

      await fireEvent.click(zoom());

      const [original, ...rest] = originals(dialog);
      expect(rest).toHaveLength(0);
      expect(present(original).getAttribute("src")).toContain(
        `/assets/${assetId(1)}/original`,
      );
      expect(present(original).hasAttribute("hidden")).toBe(true);
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      await fireEvent.load(present(original));
      await waitFor(() => {
        expect(present(original).hasAttribute("hidden")).toBe(false);
      });
      expect(dialog.querySelector("img.preview")).toBeNull();
      expect(zoom().getAttribute("aria-pressed")).toBe("true");

      await fireEvent.keyDown(dialog, { key: "-" });
      expect(originals(dialog)).toHaveLength(0);
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(zoom().getAttribute("aria-pressed")).toBe("false");
      await fireEvent.keyDown(dialog, { key: "+" });
      expect(originals(dialog)).toHaveLength(1);
      await fireEvent.keyDown(dialog, { key: "-" });
      await fireEvent.keyDown(dialog, { key: "=" });
      expect(originals(dialog)).toHaveLength(1);
    });

    it("zoom_failure_keeps_preview_with_status", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      zoom().focus();
      await fireEvent.click(zoom());

      await fireEvent.error(present(originals(dialog)[0]));

      await waitFor(() => {
        expect(viewerStatus().textContent).toContain(
          "The original can't be shown here",
        );
      });
      expect(originals(dialog)).toHaveLength(0);
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(document.activeElement).toBe(zoom());
    });

    it("late_original_of_previous_asset_is_ignored", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const stale = present(originals(dialog)[0]);

      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
      await fireEvent.load(stale);
      await fireEvent.error(stale);
      await wait(20);

      expect(dialog.textContent).toContain("2 of 3 loaded");
      expect(originals(dialog)).toHaveLength(0);
      expect(viewerStatusText()).toBe("");
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(zoom().getAttribute("aria-pressed")).toBe("false");
    });

    it("navigation_resets_zoom_and_releases_original", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const first = present(originals(dialog)[0]);
      await fireEvent.load(first);

      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));

      expect(first.hasAttribute("src")).toBe(false);
      expect(originals(dialog)).toHaveLength(0);
      expect(zoom().getAttribute("aria-pressed")).toBe("false");
      expect(dialog.querySelector('img[src*="/original"]')).toBeNull();
    });

    /** Makes `decode()` of every image wait until the test settles it. */
    const decodes: {
      image: HTMLImageElement;
      resolve: () => void;
      reject: (error: Error) => void;
    }[] = [];
    function holdDecodes() {
      Object.defineProperty(HTMLImageElement.prototype, "decode", {
        configurable: true,
        value(this: HTMLImageElement) {
          return new Promise<void>((resolve, reject) => {
            decodes.push({ image: this, resolve, reject });
          });
        },
      });
    }
    afterEach(() => {
      Reflect.deleteProperty(HTMLImageElement.prototype, "decode");
      decodes.length = 0;
    });
    const abort = () =>
      new DOMException("The source image cannot be decoded", "EncodingError");

    /** A timeline revalidation that finds nothing changed, as on window focus. */
    async function revalidate(app: ReturnType<typeof open>) {
      const answer = app.hold();
      window.dispatchEvent(new Event("focus"));
      answer(new Response(null, { status: 304 }));
      await wait(30);
    }

    it("refresh_keeps_loaded_original_without_new_request", async () => {
      const reads: string[] = [];
      const app = open(three(), (id) => {
        reads.push(id);
        return gone();
      });
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(screen.getByRole("button", { name: "Info" }));
      await waitFor(() => {
        expect(reads).toHaveLength(1);
      });
      await fireEvent.click(zoom());
      const shown = present(originals(dialog)[0]);
      await fireEvent.load(shown);
      await waitFor(() => {
        expect(shown.hasAttribute("hidden")).toBe(false);
      });

      for (const reached of [2, 3]) {
        app.replaceItems(three());
        await waitFor(() => {
          expect(reads.length).toBeGreaterThanOrEqual(reached);
        });
      }

      expect(originals(dialog)).toEqual([shown]);
      expect(shown.hasAttribute("hidden")).toBe(false);
      expect(shown.getAttribute("src")).toContain("/original");
      expect(dialog.querySelector("img.preview")).toBeNull();
      expect(dialog.querySelector('img[src*="/original"]')).toBe(shown);
    });

    it("repeated_zoom_in_keeps_loaded_original", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const shown = present(originals(dialog)[0]);
      await fireEvent.load(shown);
      const region = await waitFor(() =>
        present(dialog.querySelector<HTMLElement>(".canvas.actual")),
      );

      await fireEvent.keyDown(dialog, { key: "+" });
      await fireEvent.keyDown(dialog, { key: "=" });
      await wait(20);

      expect(originals(dialog)).toEqual([shown]);
      expect(shown.hasAttribute("hidden")).toBe(false);
      expect(dialog.querySelector("img.preview")).toBeNull();
      expect(dialog.querySelector(".canvas.actual")).toBe(region);
      expect(region.getAttribute("tabindex")).toBe("0");
      expect(zoom().getAttribute("aria-pressed")).toBe("true");
      region.focus();
      expect(document.activeElement).toBe(region);
    });

    it("late_decode_rejection_after_zoom_out_does_not_poison_retry", async () => {
      holdDecodes();
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const first = present(originals(dialog)[0]);
      await fireEvent.load(first);
      await fireEvent.keyDown(dialog, { key: "-" });
      expect(originals(dialog)).toHaveLength(0);

      present(decodes[0]).reject(abort());
      await wait(20);
      await fireEvent.keyDown(dialog, { key: "+" });

      const second = present(originals(dialog)[0]);
      expect(second).not.toBe(first);
      expect(second.hasAttribute("hidden")).toBe(true);
      expect(viewerStatusText()).toBe("");
      await fireEvent.load(second);
      present(decodes[1]).resolve();
      await waitFor(() => {
        expect(second.hasAttribute("hidden")).toBe(false);
      });
    });

    it("late_decode_after_navigation_does_not_poison_same_content", async () => {
      holdDecodes();
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      await fireEvent.load(present(originals(dialog)[0]));
      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
      await fireEvent.click(
        screen.getByRole("button", { name: "Previous photo" }),
      );

      present(decodes[0]).reject(abort());
      await wait(20);
      await fireEvent.click(zoom());

      const fresh = present(originals(dialog)[0]);
      expect(fresh.hasAttribute("hidden")).toBe(true);
      expect(viewerStatusText()).toBe("");
      expect(dialog.querySelector("img.preview")).not.toBeNull();
    });

    it("late_decode_success_after_zoom_out_is_ignored", async () => {
      holdDecodes();
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      await fireEvent.load(present(originals(dialog)[0]));
      await fireEvent.keyDown(dialog, { key: "-" });
      await fireEvent.keyDown(dialog, { key: "+" });
      const fresh = present(originals(dialog)[0]);

      present(decodes[0]).resolve();
      await wait(20);

      expect(fresh.hasAttribute("hidden")).toBe(true);
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(dialog.querySelector(".canvas.actual")).toBeNull();
      await fireEvent.load(fresh);
      present(decodes[1]).resolve();
      await waitFor(() => {
        expect(fresh.hasAttribute("hidden")).toBe(false);
      });
    });

    it("original_url_carries_content_version", async () => {
      const app = open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const before = present(originals(dialog)[0]);
      expect(
        new URL(present(before.getAttribute("src"))).searchParams.get("v"),
      ).toBe("v1");

      app.replaceItems([asset(1, { thumb_v: "v2" }), asset(2), asset(3)]);

      await waitFor(() => {
        expect(originals(dialog)[0]).not.toBe(before);
      });
      const after = present(originals(dialog)[0]);
      expect(
        new URL(present(after.getAttribute("src"))).searchParams.get("v"),
      ).toBe("v2");
    });

    it("refresh_while_original_pending_keeps_same_request", async () => {
      const app = open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const pending = present(originals(dialog)[0]);

      await revalidate(app);

      expect(originals(dialog)).toEqual([pending]);
      expect(pending.hasAttribute("hidden")).toBe(true);
      await fireEvent.load(pending);
      await waitFor(() => {
        expect(pending.hasAttribute("hidden")).toBe(false);
      });
      expect(dialog.querySelector("img.preview")).toBeNull();
    });

    it("failed_original_is_not_refetched_on_refresh_or_rezoom", async () => {
      const app = open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      await fireEvent.error(present(originals(dialog)[0]));
      await waitFor(() => {
        expect(viewerStatus().textContent).toContain(
          "The original can't be shown here",
        );
      });

      await revalidate(app);
      expect(originals(dialog)).toHaveLength(0);
      expect(viewerStatus().textContent).toContain(
        "The original can't be shown here",
      );

      await fireEvent.click(zoom());
      await fireEvent.click(zoom());

      expect(originals(dialog)).toHaveLength(0);
      expect(dialog.querySelector('img[src*="/original"]')).toBeNull();
      expect(viewerStatus().textContent).toContain(
        "The original can't be shown here",
      );
      expect(present(dialog.querySelector("img.preview"))).not.toBeNull();
      expect(dialog.querySelector(".canvas.actual")).toBeNull();
    });

    it("changed_content_drops_old_original_and_requests_new", async () => {
      const app = open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const old = present(originals(dialog)[0]);
      await fireEvent.load(old);
      await waitFor(() => {
        expect(old.hasAttribute("hidden")).toBe(false);
      });

      app.replaceItems([asset(1, { thumb_v: "v2" }), asset(2), asset(3)]);

      await waitFor(() => {
        expect(old.hasAttribute("src")).toBe(false);
      });
      expect(originals(dialog)).toHaveLength(1);
      const fresh = present(originals(dialog)[0]);
      expect(fresh).not.toBe(old);
      expect(fresh.hasAttribute("hidden")).toBe(true);
      expect(
        present(dialog.querySelector("img.preview")).getAttribute("src"),
      ).toContain("v=v2");
      await fireEvent.load(fresh);
      await waitFor(() => {
        expect(fresh.hasAttribute("hidden")).toBe(false);
      });
      expect(dialog.querySelector("img.preview")).toBeNull();
    });

    it("asset_removed_while_zoomed_closes_and_drops_original", async () => {
      const app = open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      const shown = present(originals(dialog)[0]);
      await fireEvent.load(shown);

      app.replaceItems([asset(2), asset(3)]);

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(shown.hasAttribute("src")).toBe(false);
      expect(document.querySelector("img.original")).toBeNull();
    });

    it("failed_original_keeps_preview_fitted", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      expect(dialog.querySelector(".canvas.actual")).toBeNull();

      await fireEvent.click(zoom());
      expect(dialog.querySelector(".canvas.actual")).toBeNull();
      await fireEvent.error(present(originals(dialog)[0]));

      await waitFor(() => {
        expect(viewerStatus()).not.toBeNull();
      });
      expect(dialog.querySelector(".canvas.actual")).toBeNull();
      expect(dialog.querySelector(".canvas")?.hasAttribute("tabindex")).toBe(
        false,
      );
      expect(zoom().getAttribute("aria-pressed")).toBe("true");
    });

    it("zoomed_region_is_focusable_and_keeps_arrows_for_panning", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      expect(dialog.querySelector(".canvas")?.hasAttribute("tabindex")).toBe(
        false,
      );
      await fireEvent.load(present(originals(dialog)[0]));

      const region = await waitFor(() =>
        present(dialog.querySelector<HTMLElement>(".canvas.actual")),
      );
      expect(region.getAttribute("tabindex")).toBe("0");
      expect(region.getAttribute("role")).toBe("region");
      expect(region.getAttribute("aria-label")).toBe(
        "Zoomed photo, use arrow keys to pan",
      );
      for (const key of [
        "ArrowRight",
        "ArrowLeft",
        "PageDown",
        "PageUp",
        "Home",
        "End",
      ]) {
        const proceeded = await fireEvent.keyDown(region, { key });
        expect(proceeded).toBe(true);
      }
      expect(dialog.textContent).toContain("1 of 3 loaded");

      region.focus();
      await fireEvent.keyDown(region, { key: "-" });
      expect(originals(dialog)).toHaveLength(0);
      await waitFor(() => {
        expect(document.activeElement).toBe(dialog);
      });
    });

    it("focus_moves_to_dialog_when_zoom_button_disappears", async () => {
      open([asset(1), asset(2, { kind: "video", duration_ms: 5_000 })]);
      const { dialog, zoom } = await openPhoto();
      zoom().focus();

      await fireEvent.keyDown(zoom(), { key: "ArrowRight" });

      await waitFor(() => {
        expect(screen.queryByRole("button", { name: "Zoom" })).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(dialog);
      });
    });

    it("zoom_is_absent_for_videos", async () => {
      open([asset(1, { kind: "video", duration_ms: 5_000 }), asset(2)]);
      const { dialog } = await openPhoto();

      expect(screen.queryByRole("button", { name: "Zoom" })).toBeNull();
      await fireEvent.keyDown(dialog, { key: "+" });
      expect(originals(dialog)).toHaveLength(0);
      expect(dialog.querySelector("video")).not.toBeNull();
    });

    it("zoom_is_absent_when_the_preview_failed", async () => {
      open(three());
      const { dialog } = await openPhoto();

      await fireEvent.error(present(dialog.querySelector("img.preview")));

      await waitFor(() => {
        expect(screen.queryByRole("button", { name: "Zoom" })).toBeNull();
      });
    });

    it("arrows_navigate_while_zoomed", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });

      expect(dialog.textContent).toContain("2 of 3 loaded");
      expect(originals(dialog)).toHaveLength(0);
    });

    it("original_is_never_offered_as_link_or_download", async () => {
      open(three());
      const { dialog, zoom } = await openPhoto();
      await fireEvent.click(zoom());
      await fireEvent.load(present(originals(dialog)[0]));
      await fireEvent.error(present(dialog.querySelector("img")));

      expect(
        dialog.querySelector('a[href*="/original"], [download]'),
      ).toBeNull();
      expect(
        document.querySelector('a[href*="/original"], [download]'),
      ).toBeNull();
    });
  });

  // Every pointer event here is a synthetic `PointerEvent` of type "touch" dispatched in jsdom; no real
  // touch input and no device is involved. jsdom has no pointer capture, so it is stubbed.
  describe("swipe in the viewer", () => {
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));
    let capture: MockInstance<(id: number) => void>;
    const live = (n: number) => asset(n, { has_motion: true });
    let pause: MockInstance<() => void>;
    let load: MockInstance<() => void>;
    beforeEach(() => {
      vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
      pause = vi
        .spyOn(HTMLMediaElement.prototype, "pause")
        .mockImplementation(() => undefined);
      load = vi
        .spyOn(HTMLMediaElement.prototype, "load")
        .mockImplementation(() => undefined);
      capture = vi.fn<(id: number) => void>();
      Object.defineProperty(Element.prototype, "setPointerCapture", {
        configurable: true,
        value: capture,
      });
    });
    afterEach(() => {
      vi.restoreAllMocks();
      Reflect.deleteProperty(Element.prototype, "setPointerCapture");
    });

    /**
     * One synthetic `PointerEvent` with its position, time and kind, in the order a touch screen sends
     * them. It is not real touch input: nothing here has run on a device.
     */
    function pointer(
      target: Element,
      type:
        "pointerdown" | "pointerup" | "pointercancel" | "lostpointercapture",
      at: { x: number; y: number; t: number },
      id = 1,
      kind = "touch",
      primary = id === 1,
    ) {
      const event = new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        clientX: at.x,
        clientY: at.y,
        pointerId: id,
        pointerType: kind,
        isPrimary: primary,
      });
      Object.defineProperty(event, "timeStamp", { value: at.t });
      return fireEvent(target, event);
    }
    /** A drag of the given distance in the given time, ending with `end`. */
    async function drag(
      target: Element,
      dx: number,
      dy = 0,
      ms = 300,
      end: "pointerup" | "pointercancel" = "pointerup",
    ) {
      await pointer(target, "pointerdown", { x: 200, y: 300, t: 1000 });
      await pointer(target, end, { x: 200 + dx, y: 300 + dy, t: 1000 + ms });
    }
    async function openAt(n = 1) {
      const { options } = await tiles();
      await fireEvent.click(present(options[n - 1]));
      const dialog = await screen.findByRole("dialog");
      return { dialog, stage: () => present(dialog.querySelector(".stage")) };
    }
    const position = (dialog: HTMLElement) =>
      /(\d+) of 3 loaded/.exec(dialog.textContent)?.[1];

    it("swipe_left_goes_next", async () => {
      open(three());
      const { dialog, stage } = await openAt();

      await drag(present(stage().querySelector(".canvas")), -120);

      expect(position(dialog)).toBe("2");
    });

    it("swipe_right_goes_prev", async () => {
      open(three());
      const { dialog, stage } = await openAt(2);

      await drag(present(stage().querySelector(".canvas")), 120);

      expect(position(dialog)).toBe("1");
    });

    it("short_or_vertical_drag_ignored", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await drag(canvas, -20, 0, 300);
      await drag(canvas, -100, 160, 300);
      await drag(canvas, 5, -240, 100);

      expect(position(dialog)).toBe("1");
    });

    it("pointercancel_ignored", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await drag(canvas, -120, 0, 300, "pointercancel");
      // A later lift without its own press does nothing either.
      await pointer(canvas, "pointerup", { x: 80, y: 300, t: 2000 });

      expect(position(dialog)).toBe("1");
    });

    it("second_pointer_cancels_swipe", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await pointer(canvas, "pointerdown", { x: 200, y: 300, t: 1000 }, 1);
      await pointer(canvas, "pointerdown", { x: 260, y: 300, t: 1050 }, 2);
      await pointer(canvas, "pointerup", { x: 60, y: 300, t: 1300 }, 2);
      await pointer(canvas, "pointerup", { x: 120, y: 300, t: 1310 }, 1);

      expect(position(dialog)).toBe("1");
      // The next single-finger swipe works again.
      await drag(canvas, -120);
      expect(position(dialog)).toBe("2");
    });

    it("swipe_works_after_pointer_released_outside_stage", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      // A finger lifted outside the stage: its release never reaches the stage.
      await pointer(canvas, "pointerdown", { x: 200, y: 300, t: 1000 }, 4);
      await pointer(document.body, "pointerup", { x: 20, y: 700, t: 1200 }, 4);
      expect(position(dialog)).toBe("1");

      await drag(canvas, -120);
      expect(position(dialog)).toBe("2");
    });

    it("swipe_works_after_pressed_element_removed", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));
      const pressed = document.createElement("span");
      canvas.append(pressed);

      // The pressed element goes away mid-gesture, so its release never bubbles up to the stage.
      await pointer(pressed, "pointerdown", { x: 200, y: 300, t: 1000 }, 5);
      pressed.remove();
      await pointer(pressed, "pointerup", { x: 60, y: 300, t: 1300 }, 5);
      expect(position(dialog)).toBe("1");

      await drag(canvas, -120);
      expect(position(dialog)).toBe("2");
    });

    it("lost_capture_cancels_without_navigating", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await pointer(canvas, "pointerdown", { x: 200, y: 300, t: 1000 });
      await pointer(stage(), "lostpointercapture", { x: 200, y: 300, t: 1100 });
      await pointer(canvas, "pointerup", { x: 60, y: 300, t: 1300 });
      expect(position(dialog)).toBe("1");

      await drag(canvas, -120);
      expect(position(dialog)).toBe("2");
    });

    it("second_pointer_cancels_then_next_swipe_works", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await pointer(canvas, "pointerdown", { x: 200, y: 300, t: 1000 }, 1);
      await pointer(canvas, "pointerdown", { x: 260, y: 300, t: 1050 }, 2);
      // The first finger lifts after a long drag, and the second never lifts inside the stage.
      await pointer(canvas, "pointerup", { x: 60, y: 300, t: 1300 }, 1);
      expect(position(dialog)).toBe("1");

      await drag(canvas, -120);
      expect(position(dialog)).toBe("2");
    });

    it("swipe_captures_the_pointer_when_it_starts", async () => {
      open(three());
      const { stage } = await openAt();

      await pointer(
        present(stage().querySelector(".canvas")),
        "pointerdown",
        { x: 200, y: 300, t: 1000 },
        6,
      );

      expect(capture).toHaveBeenCalledWith(6);
    });

    it("no_capture_for_video_controls", async () => {
      open([
        asset(1, { kind: "video", duration_ms: 5_000 }),
        asset(2),
        asset(3),
      ]);
      const { dialog } = await openAt();

      await pointer(
        present(dialog.querySelector("video")),
        "pointerdown",
        { x: 200, y: 300, t: 1000 },
        6,
      );

      expect(capture).not.toHaveBeenCalled();
    });

    it("no_capture_at_actual_size", async () => {
      open(three());
      const { dialog } = await openAt();
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      await fireEvent.load(present(dialog.querySelector("img.original")));
      const region = await waitFor(() =>
        present(dialog.querySelector<HTMLElement>(".canvas.actual")),
      );

      await pointer(region, "pointerdown", { x: 200, y: 300, t: 1000 }, 7);

      expect(capture).not.toHaveBeenCalled();
    });

    it("mouse_does_not_swipe", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      const canvas = present(stage().querySelector(".canvas"));

      await pointer(
        canvas,
        "pointerdown",
        { x: 200, y: 300, t: 1000 },
        1,
        "mouse",
      );
      await pointer(
        canvas,
        "pointerup",
        { x: 60, y: 300, t: 1300 },
        1,
        "mouse",
      );

      expect(position(dialog)).toBe("1");
    });

    it("swipe_disabled_at_actual_size", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      await fireEvent.load(present(dialog.querySelector("img.original")));
      const region = await waitFor(() =>
        present(dialog.querySelector<HTMLElement>(".canvas.actual")),
      );

      await drag(region, -160);

      expect(position(dialog)).toBe("1");
      expect(stage()).not.toBeNull();
    });

    it("swipe_on_video_controls_ignored", async () => {
      open([
        asset(1, { kind: "video", duration_ms: 5_000 }),
        asset(2),
        asset(3),
      ]);
      const { dialog } = await openAt();
      const player = present(dialog.querySelector("video"));

      await drag(player, -160);

      expect(position(dialog)).toBe("1");
    });

    it("swipe_releases_live_motion", async () => {
      open([live(1), live(2), live(3)]);
      const { dialog, stage } = await openAt();
      await fireEvent.click(
        screen.getByRole("button", { name: "Play Live Photo" }),
      );
      const clip = present(dialog.querySelector("video"));

      // The decorative clip does not take the gesture from the stage.
      await drag(clip, -160);

      await waitFor(() => {
        expect(position(dialog)).toBe("2");
      });
      expect(pause.mock.contexts).toContain(clip);
      expect(load).toHaveBeenCalled();
      expect(clip.hasAttribute("src")).toBe(false);
      expect(dialog.querySelectorAll("video")).toHaveLength(0);
      expect(stage()).not.toBeNull();
    });

    it("swipe_releases_the_zoom_original", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      expect(dialog.querySelectorAll("img.original")).toHaveLength(1);
      // The original is not ready, so the preview still takes the gesture.
      await drag(present(stage().querySelector(".canvas")), -160);

      expect(position(dialog)).toBe("2");
      expect(dialog.querySelectorAll("img.original")).toHaveLength(0);
    });

    it("swipe_at_last_asset_stays", async () => {
      open(three());
      const { dialog, stage } = await openAt(3);

      await drag(present(stage().querySelector(".canvas")), -160);

      expect(position(dialog)).toBe("3");
    });

    it("swipe_at_first_asset_stays", async () => {
      open(three());
      const { dialog, stage } = await openAt(1);

      await drag(present(stage().querySelector(".canvas")), 160);

      expect(position(dialog)).toBe("1");
    });

    it("swipe_keeps_focus_in_dialog", async () => {
      open(three());
      const { dialog, stage } = await openAt();
      screen.getByRole("button", { name: "Zoom" }).focus();

      await drag(present(stage().querySelector(".canvas")), -160);
      await wait(30);

      expect(position(dialog)).toBe("2");
      expect(dialog.contains(document.activeElement)).toBe(true);
    });
  });

  describe("Live Photo playback", () => {
    const live = (n: number, extra: Record<string, unknown> = {}) =>
      asset(n, { has_motion: true, ...extra });
    const trio = () => [live(1), live(2), live(3)];
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));
    const LABEL = "Play Live Photo";
    const NOTICE = "The Live Photo can't be played here";

    let play: MockInstance<() => Promise<void>>;
    let pause: MockInstance<() => void>;
    let load: MockInstance<() => void>;

    beforeEach(() => {
      play = vi
        .spyOn(HTMLMediaElement.prototype, "play")
        .mockResolvedValue(undefined);
      pause = vi
        .spyOn(HTMLMediaElement.prototype, "pause")
        .mockImplementation(() => undefined);
      load = vi
        .spyOn(HTMLMediaElement.prototype, "load")
        .mockImplementation(() => undefined);
    });
    afterEach(() => {
      play.mockRestore();
      pause.mockRestore();
      load.mockRestore();
    });

    async function openLive(n = 1) {
      const { options } = await tiles();
      await fireEvent.click(present(options[n - 1]));
      const dialog = await screen.findByRole("dialog");
      return {
        dialog,
        button: () => screen.queryByRole("button", { name: LABEL }),
        videos: () => [...dialog.querySelectorAll<HTMLVideoElement>("video")],
      };
    }
    const press = (button: HTMLElement | null) =>
      fireEvent.click(present(button));
    const next = () =>
      fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    const previous = () =>
      fireEvent.click(screen.getByRole("button", { name: "Previous photo" }));
    const released = (video: HTMLVideoElement) => {
      expect(pause.mock.contexts).toContain(video);
      expect(video.hasAttribute("src")).toBe(false);
    };

    it("live_control_only_for_photos_with_motion", async () => {
      open([
        live(1),
        asset(2),
        asset(3, { has_motion: false }),
        asset(4, { kind: "video", duration_ms: 5_000, has_motion: false }),
        asset(5, { kind: "video", duration_ms: 5_000, has_motion: true }),
      ]);
      const { dialog, button, videos } = await openLive();

      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(present(dialog.querySelector(".badge")).textContent).toBe("LIVE");
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      expect(button()).toBeNull();
      expect(dialog.querySelector(".badge")).toBeNull();
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      expect(button()).not.toBeNull();

      for (const label of ["2", "3"]) {
        await next();
        expect(dialog.textContent).toContain(`${label} of 5 loaded`);
        expect(button()).toBeNull();
        expect(dialog.querySelector(".badge")).toBeNull();
      }
      await next();
      expect(dialog.textContent).toContain("4 of 5 loaded");
      expect(button()).toBeNull();
      expect(present(videos()[0]).getAttribute("src")).toContain(
        `/assets/${assetId(4)}/original`,
      );
      await next();
      expect(button()).toBeNull();
      expect(videos()).toHaveLength(1);
      expect(present(videos()[0]).getAttribute("src")).toContain(
        `/assets/${assetId(5)}/original`,
      );
      expect(document.body.innerHTML).not.toContain("/motion");

      for (let step = 0; step < 4; step++) await previous();
      await fireEvent.error(present(dialog.querySelector("img.preview")));
      await waitFor(() => {
        expect(button()).toBeNull();
      });
      expect(dialog.querySelector(".badge")).toBeNull();
    });

    it("motion_requested_only_on_user_action", async () => {
      open(trio());
      const { dialog, button, videos } = await openLive();

      await fireEvent.mouseOver(present(button()));
      await fireEvent.focus(present(button()));
      await next();
      await previous();
      expect(document.body.innerHTML).not.toContain("/motion");
      expect(videos()).toHaveLength(0);
      expect(play).not.toHaveBeenCalled();

      await press(button());

      expect(videos()).toHaveLength(1);
      expect(present(videos()[0]).getAttribute("src")).toContain(
        `/assets/${assetId(1)}/motion`,
      );
      expect(play).toHaveBeenCalledTimes(1);
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      expect(dialog.querySelectorAll('[src*="/motion"]')).toHaveLength(1);
    });

    it("motion_plays_once_and_returns_to_still", async () => {
      open(trio());
      const { dialog, button, videos } = await openLive();

      await press(button());

      const player = present(videos()[0]);
      expect(player.hasAttribute("tabindex")).toBe(false);
      expect(player.hasAttribute("controls")).toBe(false);
      expect(player.hasAttribute("loop")).toBe(false);
      expect(player.hasAttribute("autoplay")).toBe(false);
      expect(player.hasAttribute("playsinline")).toBe(true);
      expect(player.getAttribute("preload")).toBe("auto");
      expect(player.getAttribute("aria-label")).toBe(
        `${photoLabel("2026-07-12T10:00:01")}, Live Photo`,
      );
      expect(dialog.querySelector("img.preview")).not.toBeNull();

      await fireEvent.ended(player);

      expect(videos()).toHaveLength(0);
      released(player);
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(viewerStatusText()).toBe("");

      await press(button());
      expect(videos()).toHaveLength(1);
      await press(button());
      expect(videos()).toHaveLength(0);
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
    });

    async function expectFallback(app: {
      button: () => HTMLElement | null;
      videos: () => HTMLVideoElement[];
      dialog: HTMLElement;
    }) {
      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(NOTICE);
      });
      expect(app.videos()).toHaveLength(0);
      expect(app.dialog.querySelector("img.preview")).not.toBeNull();
      expect(app.button()).toBeNull();
      await waitFor(() => {
        expect(app.dialog.contains(document.activeElement)).toBe(true);
      });
      expect(document.activeElement).not.toBe(document.body);
      expect(play).toHaveBeenCalledTimes(1);
      await next();
      await previous();
      expect(app.button()).toBeNull();
      expect(app.videos()).toHaveLength(0);
      expect(play).toHaveBeenCalledTimes(1);
    }

    it("motion_failure_keeps_still_with_status", async () => {
      open(trio());
      const app = await openLive();
      present(app.button()).focus();
      await press(app.button());

      await fireEvent.error(present(app.videos()[0]));

      await expectFallback(app);
    });

    it("motion_failure_keeps_still_with_status_on_rejected_play", async () => {
      play.mockRejectedValue(new DOMException("no codec", "NotSupportedError"));
      open(trio());
      const app = await openLive();
      present(app.button()).focus();

      await press(app.button());

      await expectFallback(app);
    });

    it("not_allowed_retries_muted_once", async () => {
      play
        .mockRejectedValueOnce(new DOMException("blocked", "NotAllowedError"))
        .mockResolvedValue(undefined);
      open(trio());
      const { dialog, button, videos } = await openLive();

      await press(button());

      await waitFor(() => {
        expect(play).toHaveBeenCalledTimes(2);
      });
      const player = present(videos()[0]);
      expect(player.muted).toBe(true);
      expect(viewerStatusText()).toBe("");
      expect(dialog.querySelector("video")).toBe(player);
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
    });

    it("not_allowed_twice_is_a_failure", async () => {
      play.mockRejectedValue(new DOMException("blocked", "NotAllowedError"));
      open(trio());
      const { dialog, button, videos } = await openLive();

      await press(button());

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(NOTICE);
      });
      expect(play).toHaveBeenCalledTimes(2);
      expect(videos()).toHaveLength(0);
      expect(button()).toBeNull();
      expect(dialog.contains(document.activeElement)).toBe(true);
    });

    it("other_rejection_is_a_failure_without_retry", async () => {
      play.mockRejectedValue(new DOMException("interrupted", "AbortError"));
      open(trio());
      const { button, videos } = await openLive();

      await press(button());

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(NOTICE);
      });
      expect(play).toHaveBeenCalledTimes(1);
      expect(videos()).toHaveLength(0);
    });

    it("late_motion_error_after_release_is_ignored", async () => {
      let reject!: (error: Error) => void;
      play.mockReturnValue(
        new Promise<void>((_resolve, fail) => {
          reject = fail;
        }),
      );
      open(trio());
      const { dialog, button, videos } = await openLive();
      await press(button());
      const old = present(videos()[0]);

      await next();
      await fireEvent.error(old);
      reject(new DOMException("aborted", "AbortError"));
      await wait(20);
      await previous();

      expect(dialog.textContent).toContain("1 of 3 loaded");
      expect(viewerStatusText()).toBe("");
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(videos()).toHaveLength(0);
    });

    it("navigation_close_and_refresh_release_motion", async () => {
      const app = open(trio());
      const { dialog, button, videos } = await openLive();

      await press(button());
      const first = present(videos()[0]);
      await next();
      released(first);
      expect(load).toHaveBeenCalled();
      expect(videos()).toHaveLength(0);

      await press(button());
      const second = present(videos()[0]);
      app.replaceItems([live(1), live(2, { favourite: true }), live(3)]);
      await wait(50);
      expect(videos()).toEqual([second]);
      expect(second.getAttribute("src")).toContain(
        `/assets/${assetId(2)}/motion`,
      );
      expect(play).toHaveBeenCalledTimes(2);

      app.replaceItems([live(1), asset(2), live(3)]);
      await waitFor(() => {
        expect(videos()).toHaveLength(0);
      });
      released(second);
      expect(button()).toBeNull();
      expect(dialog.querySelector("img.preview")).not.toBeNull();

      await next();
      await press(button());
      const third = present(videos()[0]);
      await fireEvent.keyDown(dialog, { key: "Escape" });
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      released(third);
      expect(document.querySelector("video")).toBeNull();
    });

    it("zoom_stops_motion_and_hides_live", async () => {
      open(trio());
      const { dialog, button, videos } = await openLive();
      const triggers: [string, () => Promise<unknown>][] = [
        [
          "button",
          () => fireEvent.click(screen.getByRole("button", { name: "Zoom" })),
        ],
        ["plus", () => fireEvent.keyDown(dialog, { key: "+" })],
        ["equals", () => fireEvent.keyDown(dialog, { key: "=" })],
      ];

      for (const [, trigger] of triggers) {
        await press(button());
        const player = present(videos()[0]);

        await trigger();

        released(player);
        expect(videos()).toHaveLength(0);
        expect(button()).toBeNull();
        expect(dialog.querySelector(".badge")).toBeNull();
        expect(dialog.querySelectorAll("img.original")).toHaveLength(1);

        await fireEvent.keyDown(dialog, { key: "-" });
        expect(present(button()).getAttribute("aria-pressed")).toBe("false");
        expect(videos()).toHaveLength(0);
      }
    });

    it("arrows_navigate_while_motion_plays", async () => {
      open(trio());
      const { dialog, button, videos } = await openLive();
      await press(button());
      const player = present(videos()[0]);
      present(button()).focus();

      await fireEvent.keyDown(present(button()), { key: "ArrowRight" });

      expect(dialog.textContent).toContain("2 of 3 loaded");
      released(player);
      expect(videos()).toHaveLength(0);
    });

    it("focus_returns_to_dialog_when_live_control_disappears", async () => {
      open([live(1), asset(2), live(3)]);
      const { dialog, button } = await openLive();

      present(button()).focus();
      await fireEvent.keyDown(present(button()), { key: "ArrowRight" });
      await waitFor(() => {
        expect(button()).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(dialog);
      });

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });
      present(button()).focus();
      await fireEvent.keyDown(present(button()), { key: "+" });
      await waitFor(() => {
        expect(button()).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(dialog);
      });
    });

    it("motion_is_never_offered_as_link_or_download", async () => {
      open(trio());
      const { dialog, button, videos } = await openLive();
      const offered = () =>
        document.querySelector(
          'a[href*="/motion"], [download], a[href*="/original"]',
        );

      expect(offered()).toBeNull();
      await press(button());
      expect(offered()).toBeNull();
      await fireEvent.ended(present(videos()[0]));
      expect(offered()).toBeNull();
      await press(button());
      await fireEvent.error(present(videos()[0]));
      await waitFor(() => {
        expect(dialog.textContent).toContain(NOTICE);
      });
      expect(offered()).toBeNull();
      expect(dialog.querySelector("a")).toBeNull();
    });
  });

  describe("Favourites view", () => {
    const radio = place;
    const mine = () => [
      asset(1, { favourite: true }),
      asset(2),
      asset(3, { favourite: true }),
    ];
    const lastNavigation = (app: ReturnType<typeof open>) =>
      app.ctx.calls.navigate.at(-1);
    const monthReads = (app: ReturnType<typeof open>) =>
      app.ctx.calls.api.filter((call) =>
        call.startsWith("GET /api/photos/v1/timeline/buckets/2026-07"),
      );

    it("favourites_view_switch_sets_route", async () => {
      const app = open(mine());
      await tiles();
      expect(sidebar()).not.toBeNull();
      expect(chosen("Timeline")).toBe("page");

      await fireEvent.click(radio("Favourites"));

      expect(lastNavigation(app)).toEqual({
        path: "/?view=favourites",
        replace: false,
      });
      await waitFor(() => {
        expect(chosen("Favourites")).toBe("page");
      });

      await fireEvent.click(radio("Timeline"));

      expect(lastNavigation(app)).toEqual({ path: "/", replace: false });
      await waitFor(() => {
        expect(chosen("Timeline")).toBe("page");
      });
    });

    it("favourites_view_lists_only_favourites", async () => {
      const app = open(mine(), gone, { kind: "user" }, "/?view=favourites");

      const { options } = await tiles();

      expect(options).toHaveLength(2);
      expect(options.map((option) => option.id)).toEqual([
        `asset-${assetId(1)}`,
        `asset-${assetId(3)}`,
      ]);
      expect(chosen("Favourites")).toBe("page");
      expect(app.ctx.calls.api).toContain(
        "GET /api/photos/v1/timeline/buckets?view=favourites",
      );
      expect(monthReads(app)).toContain(
        "GET /api/photos/v1/timeline/buckets/2026-07?view=favourites",
      );
    });

    const labelled = () =>
      [...document.querySelectorAll("section[data-month-key]")].map((section) =>
        section.getAttribute("aria-label"),
      );

    it("switching_to_favourites_ignores_stale_timeline_list", async () => {
      const app = open(mine());
      await tiles();
      // A list read of All photos is running when the member switches.
      const release = app.holdList();
      app.emit();
      await waitFor(() => {
        expect(
          app.ctx.calls.api.filter((call) =>
            call.startsWith("GET /api/photos/v1/timeline/buckets?"),
          ).length,
        ).toBeGreaterThan(1);
      });

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(labelled()).toEqual(["July 2026 (2 items)"]);
      });
      release(
        json(
          { buckets: [{ key: "2026-07", count: 3, etag: '"late"' }] },
          '"late-list"',
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(labelled()).toEqual(["July 2026 (2 items)"]);
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(2);
    });

    it("switching_to_favourites_ignores_pending_same_month_load", async () => {
      const app = open(mine());
      await tiles();
      // A read of July for All photos is in flight when the member switches.
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(monthReads(app).length).toBeGreaterThan(1);
      });

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(monthReads(app)).toContain(
          "GET /api/photos/v1/timeline/buckets/2026-07?view=favourites",
        );
      });
      release(json({ items: mine() }, '"late-month"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(
        [...document.querySelectorAll('[role="option"]')].map(
          (option) => option.id,
        ),
      ).toEqual([`asset-${assetId(1)}`, `asset-${assetId(3)}`]);
    });

    it("genuine_removal_still_advances_in_favourites", async () => {
      open(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3, { favourite: true }),
        ],
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      const dialog = await screen.findByRole("dialog");

      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));

      await waitFor(() => {
        expect(dialog.textContent).toContain("1 of 2 loaded");
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(
        dialog.querySelector("img.preview")?.getAttribute("src"),
      ).toContain(assetId(2));
    });

    it("unfavourite_after_arrowing_across_months_removes_item_in_favourites", async () => {
      const months = ["2026-07", "2026-06", "2026-05", "2026-04"];
      open(
        months.map((key, n) =>
          asset(n + 1, { taken_local: `${key}-12T10:00:01`, favourite: true }),
        ),
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      await tiles();
      const jump = async (to: number) => {
        await fireEvent.input(
          screen.getByRole("slider", { name: "Jump to month" }),
          {
            target: { value: String(to) },
          },
        );
        await waitFor(() => {
          expect(
            document
              .querySelector(`[data-month-key="${months[to] ?? ""}"]`)
              ?.getAttribute("data-loaded"),
          ).toBe("true");
        });
      };
      await jump(3);
      await jump(0);
      await fireEvent.click(
        present(document.querySelector<HTMLElement>('[role="option"]')),
      );
      const dialog = await screen.findByRole("dialog");
      for (let step = 0; step < 3; step++)
        await fireEvent.click(
          screen.getByRole("button", { name: "Next photo" }),
        );
      expect(dialog.textContent).toContain("4 of 4 loaded");

      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));

      // The last asset left the view, so the previous one is shown.
      await waitFor(() => {
        expect(dialog.textContent).toContain("3 of 3 loaded");
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(
        dialog.querySelector("img.preview")?.getAttribute("src"),
      ).toContain(assetId(3));
    });

    it("no_view_switch_for_link_sessions", async () => {
      open(mine(), gone, { kind: "link" });
      await tiles();

      expect(screen.queryByRole("radiogroup")).toBeNull();
      expect(screen.queryByRole("radio")).toBeNull();
    });

    it("unfavourite_in_favourites_view_advances_or_closes_with_focus_safe", async () => {
      open(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3, { favourite: true }),
        ],
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      const { options } = await tiles();
      await fireEvent.click(present(options[1]));
      const dialog = await screen.findByRole("dialog");
      const unfavourite = async () => {
        const button = screen.getByRole("button", { name: "Favourite" });
        button.focus();
        await fireEvent.click(button);
      };
      expect(dialog.textContent).toContain("2 of 3 loaded");

      // In the middle: the next photo takes its place.
      await unfavourite();
      await waitFor(() => {
        expect(dialog.textContent).toContain("2 of 2 loaded");
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(
        dialog.querySelector("img.preview")?.getAttribute("src"),
      ).toContain(assetId(3));
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });
      expect(
        screen
          .getByRole("button", { name: "Favourite" })
          .getAttribute("aria-pressed"),
      ).toBe("true");

      // The last: the previous photo.
      await unfavourite();
      await waitFor(() => {
        expect(dialog.textContent).toContain("1 of 1 loaded");
      });
      expect(
        dialog.querySelector("img.preview")?.getAttribute("src"),
      ).toContain(assetId(1));
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });

      // The only one left: the viewer closes and focus is not lost to the page.
      await unfavourite();
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(radio("Favourites"));
      });
      expect(screen.getByText("No favourites yet")).not.toBeNull();
    });

    it("deep_scroll_then_favourites_renders_first_tiles", async () => {
      // Twenty-four months, only the newest holds a favourite.
      const months = Array.from(
        { length: 24 },
        (_, n) =>
          `${String(2026 - Math.floor(n / 12))}-${String(12 - (n % 12)).padStart(2, "0")}`,
      );
      open(
        months.map((key, n) =>
          asset(n + 1, {
            taken_local: `${key}-12T10:00:01`,
            favourite: n === 0,
          }),
        ),
      );
      await tiles();
      const timeline = screen.getByRole("listbox", { name: "Photo timeline" });
      let top = 0;
      Object.defineProperty(timeline, "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });
      top = 5000;
      await fireEvent.scroll(timeline);

      await fireEvent.click(radio("Favourites"));

      await waitFor(() => {
        expect(document.querySelectorAll('[role="option"]')).toHaveLength(1);
      });
      const fresh = screen.getByRole("listbox", { name: "Photo timeline" });
      expect(fresh).not.toBe(timeline);
      const described = fresh.getAttribute("aria-activedescendant");
      expect(document.getElementById(described ?? "")).not.toBeNull();
      expect(
        document.querySelector(
          `[data-month-key="${months[0] ?? ""}"] [role="option"]`,
        ),
      ).not.toBeNull();
    });

    const states = (app: ReturnType<typeof open>) => {
      const answers: (() => void)[] = [];
      app.answerState(
        (init) =>
          new Promise<Response>((resolve) => {
            const body = JSON.parse(bodyOf(init)) as { assets: string[] };
            answers.push(() => {
              resolve(
                json(
                  {
                    results: body.assets.map((id) => ({
                      id,
                      status: "updated",
                    })),
                  },
                  '"s"',
                ),
              );
            });
          }),
      );
      return answers;
    };
    const favouritesOf = (ids: number[]) =>
      ids.map((n) => asset(n, { favourite: true }));
    const shownAsset = (dialog: HTMLElement) =>
      dialog.querySelector("img.preview")?.getAttribute("src") ?? "";

    it("unfavourite_after_earlier_removal_selects_previous_neighbour", async () => {
      const app = open(
        favouritesOf([1, 2, 3, 4]),
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      const answers = states(app);
      const { options } = await tiles();
      await fireEvent.click(present(options[3]));
      const dialog = await screen.findByRole("dialog");
      expect(dialog.textContent).toContain("4 of 4 loaded");
      screen.getByRole("button", { name: "Favourite" }).focus();
      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
      await waitFor(() => {
        expect(answers).toHaveLength(1);
      });

      // The first photo is removed while the write is on its way: the shown one is now third of three.
      app.replaceItems(favouritesOf([2, 3, 4]));
      await waitFor(() => {
        expect(dialog.textContent).toContain("3 of 3 loaded");
      });
      app.setItems(favouritesOf([2, 3]));
      answers[0]?.();

      await waitFor(() => {
        expect(shownAsset(dialog)).toContain(assetId(3));
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });
    });

    it("unfavourite_after_earlier_removal_selects_next_neighbour", async () => {
      const app = open(
        favouritesOf([1, 2, 3, 4]),
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      const answers = states(app);
      const { options } = await tiles();
      await fireEvent.click(present(options[1]));
      const dialog = await screen.findByRole("dialog");
      expect(dialog.textContent).toContain("2 of 4 loaded");
      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
      await waitFor(() => {
        expect(answers).toHaveLength(1);
      });

      app.replaceItems(favouritesOf([2, 3, 4]));
      await waitFor(() => {
        expect(dialog.textContent).toContain("1 of 3 loaded");
      });
      app.setItems(favouritesOf([3, 4]));
      answers[0]?.();

      await waitFor(() => {
        expect(shownAsset(dialog)).toContain(assetId(3));
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
    });

    // Two months, so other assets stay loaded when the shown one goes.
    const twoMonths = () => [
      asset(1, { taken_local: "2026-07-12T10:00:01" }),
      asset(2, { taken_local: "2026-06-12T10:00:01" }),
      asset(3, { taken_local: "2026-06-12T10:00:02" }),
    ];

    it("favourite_in_all_photos_then_403_closes_viewer", async () => {
      const app = open(twoMonths());
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      await screen.findByRole("dialog");
      app.failNext(403);

      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(
        document.querySelectorAll('[role="option"]').length,
      ).toBeGreaterThan(0);
    });

    it("favourite_in_all_photos_then_unrelated_removal_closes", async () => {
      const app = open(twoMonths());
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      await screen.findByRole("dialog");
      // Another device removes the photo while the member's write is read back.
      const release = app.hold();

      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      await waitFor(() => {
        expect(monthLoaded()).toBe(false);
      });
      release(json({ items: [] }, '"gone"'));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    });

    it("refavourite_then_removal_closes", async () => {
      const app = open(
        favouritesOf([1, 2, 3]).map((item, n) =>
          n === 0
            ? { ...item, taken_local: "2026-07-12T10:00:01" }
            : { ...item, taken_local: "2026-06-12T10:00:0" + String(n) },
        ),
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      const dialog = await screen.findByRole("dialog");
      const release = app.holdList();

      // Unfavourite, then favourite again before the read after the first write answers.
      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      await waitFor(() => {
        expect(
          screen
            .getByRole("button", { name: "Favourite" })
            .getAttribute("aria-busy"),
        ).toBeNull();
      });
      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));
      await waitFor(() => {
        expect(app.writes).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        favourite: true,
      });
      await waitFor(() => {
        expect(
          app.ctx.calls.api.filter((call) =>
            call.startsWith("GET /api/photos/v1/timeline/buckets?"),
          ).length,
        ).toBeGreaterThan(2);
      });
      // The photo vanishes for another reason: the held answer no longer lists its month.
      release(
        json(
          { buckets: [{ key: "2026-06", count: 2, etag: '"june"' }] },
          '"gone-list"',
        ),
      );

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(dialog.isConnected).toBe(true);
    });
  });

  describe("Archive", () => {
    const archive = () => action("Archive");
    const unarchive = () => screen.queryByRole("button", { name: "Unarchive" });
    const either = () => archive() ?? unarchive();
    const heart = () => screen.getByRole("button", { name: "Favourite" });
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));
    const FAVOURITES = "/?view=favourites";
    const unarchived = (...ns: number[]) =>
      ns.map((n) => asset(n, { favourite: true, archived: false }));
    const states = (app: ReturnType<typeof open>) => {
      const requests: {
        resolve: () => void;
        reject: (error: unknown) => void;
        signal: AbortSignal | undefined;
      }[] = [];
      app.answerState(
        (init) =>
          new Promise<Response>((resolve, reject) => {
            const body = JSON.parse(bodyOf(init)) as { assets: string[] };
            requests.push({
              signal: init?.signal ?? undefined,
              reject,
              resolve: () => {
                resolve(
                  json(
                    {
                      results: body.assets.map((id) => ({
                        id,
                        status: "updated",
                      })),
                    },
                    '"s"',
                  ),
                );
              },
            });
          }),
      );
      return requests;
    };
    const failing = (app: ReturnType<typeof open>) => {
      app.answerState(() => new Response(null, { status: 500 }));
    };
    async function openAt(index: number) {
      const { options } = await tiles();
      await fireEvent.click(present(options[index]));
      return screen.findByRole("dialog");
    }
    const shown = (dialog: HTMLElement) =>
      dialog.querySelector("img.preview")?.getAttribute("src") ?? "";
    const reads = (app: ReturnType<typeof open>) => {
      const calls = app.ctx.calls.api;
      const write = calls.indexOf("POST /api/photos/v1/assets/state");
      return calls
        .slice(write + 1)
        .filter((call) =>
          call.startsWith("GET /api/photos/v1/timeline/buckets/2026-07"),
        );
    };

    it("archive_sends_state_for_current_asset", async () => {
      const app = open(three());
      await openAt(1);

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(2).id],
        archived: true,
      });
    });

    it("archive_label_flips_only_after_success", async () => {
      const app = open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      const requests = states(app);
      await openAt(0);
      expect(unarchive()).toBeNull();

      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(requests).toHaveLength(1);
      });

      // Nothing flips before the server answers.
      expect(present(archive()).getAttribute("aria-busy")).toBe("true");
      requests[0]?.resolve();
      await waitFor(() => {
        expect(unarchive()).not.toBeNull();
      });
      expect(archive()).toBeNull();
      await fireEvent.click(present(unarchive()));
      await waitFor(() => {
        expect(requests).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        archived: false,
      });
    });

    it("archive_failure_keeps_label_with_status_and_focus", async () => {
      const app = open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      failing(app);
      await openAt(0);
      present(archive()).focus();

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(
          "The photo couldn't be archived",
        );
      });
      expect(present(archive()).getAttribute("aria-pressed")).toBeNull();
      expect(document.activeElement).toBe(archive());
      expect(present(archive()).hasAttribute("aria-busy")).toBe(false);
      // Moving on forgets the failure.
      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
      expect(viewerStatusText()).toBe("");
    });

    describe("archive_failure_status_text", () => {
      const problem = (title: string) =>
        new Response(
          JSON.stringify({ type: "about:blank", title, status: 500 }),
          {
            status: 500,
            headers: { "content-type": "application/problem+json" },
          },
        );
      const failures: [string, (id: string) => Response | Promise<Response>][] =
        [
          ["problem_with_empty_title", () => problem("")],
          ["problem_with_server_title", () => problem("Server exploded")],
          [
            "network_rejection",
            () => Promise.reject(new TypeError("Failed to fetch")),
          ],
          [
            "not_found_result",
            (id) => json({ results: [{ id, status: "not-found" }] }, '"s"'),
          ],
        ];
      for (const [name, answer] of failures)
        for (const [verb, route, items, label] of [
          ["archived", "/", unarchived(1, 2), "Archive"],
          [
            "unarchived",
            "/?view=archive",
            [asset(1, { archived: true }), asset(2, { archived: true })],
            "Unarchive",
          ],
        ] as const)
          it(`${name}_${verb}`, async () => {
            const app = open(
              [...items],
              gone,
              { kind: "user" },
              route === "/" ? FAVOURITES : route,
            );
            app.answerState((init) =>
              answer(
                (JSON.parse(bodyOf(init)) as { assets: string[] }).assets[0] ??
                  "",
              ),
            );
            await openAt(0);
            // The region is there before anything happens, with nothing in it.
            expect(viewerStatus().textContent).toBe("");

            await fireEvent.click(present(action(label)));

            await waitFor(() => {
              expect(viewerStatus().textContent).toBe(
                `The photo couldn't be ${verb}`,
              );
            });
            expect(
              within(screen.getByRole("dialog")).getAllByRole("status"),
            ).toHaveLength(1);
            expect(present(action(label))).not.toBeNull();
          });
    });

    it("favourite_failure_keeps_its_text_in_the_same_region", async () => {
      const app = open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      failing(app);
      await openAt(0);
      const region = viewerStatus();

      await fireEvent.click(heart());

      await waitFor(() => {
        expect(region.textContent).toBe("The favourite couldn't be saved");
      });
      expect(viewerStatus()).toBe(region);
    });

    it("archive_uses_item_archived_in_favourites", async () => {
      open(
        [
          asset(1, { favourite: true, archived: true }),
          asset(2, { favourite: true, archived: false }),
        ],
        gone,
        { kind: "user" },
        FAVOURITES,
      );
      await openAt(0);
      expect(unarchive()).not.toBeNull();
      expect(archive()).toBeNull();

      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));

      expect(archive()).not.toBeNull();
      expect(unarchive()).toBeNull();
    });

    it("unarchive_failure_says_so", async () => {
      const app = open(
        [asset(1, { archived: true }), asset(2, { archived: true })],
        gone,
        { kind: "user" },
        "/?view=archive",
      );
      failing(app);
      await openAt(0);

      await fireEvent.click(present(unarchive()));

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(
          "The photo couldn't be unarchived",
        );
      });
      expect(unarchive()).not.toBeNull();
    });

    it("archive_in_timeline_advances_to_confirmed_neighbour_with_status", async () => {
      const app = open(three());
      const dialog = await openAt(1);
      present(archive()).focus();

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(shown(dialog)).toContain(assetId(3));
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(dialog.textContent).toContain("2 of 2 loaded");
      // The message stays in the viewer, which moved on to the next photo.
      expect(viewerStatus().textContent).toBe("Archived");
      expect(dialog.contains(viewerStatus())).toBe(true);
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(2).id],
        archived: true,
      });
      // The next press moves on and the message goes with the member's own navigation.
      await fireEvent.click(
        screen.getByRole("button", { name: "Previous photo" }),
      );
      expect(viewerStatusText()).toBe("");
    });

    it("archive_last_item_closes_with_status", async () => {
      open([asset(1)]);
      await openAt(0);

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      // The viewer is gone, so the message is announced outside it, and focus is not lost.
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Archived");
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(place("Timeline"));
      });
      expect(screen.getByText("No photos yet")).not.toBeNull();
    });

    it("viewer_status_node_survives_archive_advance", async () => {
      open(three());
      const dialog = await openAt(1);
      const region = viewerStatus();
      expect(region.textContent).toBe("");
      present(archive()).focus();

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(shown(dialog)).toContain(assetId(3));
      });
      await waitFor(() => {
        expect(viewerStatus().textContent).toBe("Archived");
      });
      // The same node that was there before the change carries the message.
      expect(viewerStatus()).toBe(region);
      expect(region.isConnected).toBe(true);
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });
    });

    it("root_status_node_is_present_before_last_item_close", async () => {
      open([asset(1)]);
      const region = pageStatus();
      expect(region.textContent).toBe("");
      await openAt(0);

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Archived");
      });
      expect(pageStatus()).toBe(region);
      await waitFor(() => {
        expect(document.activeElement).toBe(place("Timeline"));
      });
    });

    it("repeated_announcement_changes_text", async () => {
      const app = open([asset(1)]);
      const region = pageStatus();
      const seen: string[] = [];
      const watch = new MutationObserver(() => {
        seen.push(region.textContent);
      });
      watch.observe(region, {
        childList: true,
        characterData: true,
        subtree: true,
      });

      // Two photos in a row are each the last one in the view and each say "Archived".
      await fireEvent.click(present((await tiles()).options[0]));
      await screen.findByRole("dialog");
      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Archived");
      });
      app.replaceItems([asset(2)]);
      await waitFor(() => {
        expect(document.getElementById(`asset-${assetId(2)}`)).not.toBeNull();
      });
      await fireEvent.click(present((await tiles()).options[0]));
      await screen.findByRole("dialog");
      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Archived");
      });
      await wait(20);
      watch.disconnect();

      // Each message arrived as an empty region that then got its text.
      const arrivals = seen.reduce(
        (count, text, n) =>
          text === "Archived" && seen[n - 1] !== "Archived" ? count + 1 : count,
        0,
      );
      expect(arrivals).toBe(2);
      expect(seen).toContain("");
      expect(pageStatus()).toBe(region);
    });

    it("failure_status_uses_stable_region", async () => {
      const app = open(three());
      failing(app);
      const dialog = await openAt(1);
      const region = viewerStatus();
      present(archive()).focus();

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(
          "The photo couldn't be archived",
        );
      });
      expect(viewerStatus()).toBe(region);
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(document.activeElement).toBe(archive());
    });

    it("archive_in_favourites_view_keeps_item", async () => {
      open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      const dialog = await openAt(0);

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(unarchive()).not.toBeNull();
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(dialog.textContent).toContain("1 of 2 loaded");
      expect(shown(dialog)).toContain(assetId(1));
      expect(viewerStatus().textContent).toBe("Archived");
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(2);
    });

    it("no_archive_action_when_state_unknown_in_favourites", async () => {
      const app = open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      app.listArchived(false);
      await openAt(0);

      expect(either()).toBeNull();
      // Favourite is there as ever.
      expect(heart()).not.toBeNull();
    });

    it("archive_known_from_the_view_when_items_lack_the_flag", async () => {
      const app = open(three());
      app.listArchived(false);
      await openAt(0);
      expect(archive()).not.toBeNull();
      expect(unarchive()).toBeNull();
    });

    it("favourite_and_archive_writes_are_serialised_per_asset", async () => {
      const app = open(unarchived(1, 2), gone, { kind: "user" }, FAVOURITES);
      const requests = states(app);
      await openAt(0);
      present(heart()).focus();

      await fireEvent.click(heart());
      await waitFor(() => {
        expect(requests).toHaveLength(1);
      });

      for (const button of [heart(), present(archive())]) {
        expect(button.getAttribute("aria-busy")).toBe("true");
        expect(button.getAttribute("aria-disabled")).toBe("true");
      }
      await fireEvent.click(present(archive()));
      await wait(10);
      expect(requests).toHaveLength(1);
      expect(document.activeElement).toBe(heart());
      requests[0]?.resolve();
      await waitFor(() => {
        expect(present(archive()).hasAttribute("aria-busy")).toBe(false);
      });
      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(requests).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        archived: true,
      });
    });

    it("newer_archive_confirmation_survives_older_refresh", async () => {
      const app = open(unarchived(1, 2, 3), gone, { kind: "user" }, FAVOURITES);
      await openAt(0);
      const releaseFirst = app.hold();

      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(reads(app)).toHaveLength(1);
      });
      expect(unarchive()).not.toBeNull();
      const releaseSecond = app.hold();

      await fireEvent.click(present(unarchive()));
      await waitFor(() => {
        expect(app.writes).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        archived: false,
      });
      await waitFor(() => {
        expect(archive()).not.toBeNull();
      });

      // The first read answers with the state before the second write.
      releaseFirst(
        json(
          {
            items: [
              asset(1, { favourite: true, archived: true }),
              ...unarchived(2, 3),
            ],
          },
          '"r1"',
        ),
      );
      await waitFor(() => {
        expect(reads(app)).toHaveLength(2);
      });
      expect(archive()).not.toBeNull();
      expect(unarchive()).toBeNull();

      releaseSecond(
        json(
          { items: unarchived(1, 2, 3).map((item) => ({ ...item })) },
          '"r2"',
        ),
      );
      await waitFor(() => {
        expect(present(archive()).hasAttribute("aria-busy")).toBe(false);
      });
      await wait(0);
      expect(archive()).not.toBeNull();
      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(app.writes).toHaveLength(3);
      });
      expect(app.writes[2]?.body).toEqual({
        assets: [asset(1).id],
        archived: true,
      });
    });

    it("late_archive_response_ignored_after_navigation_and_close", async () => {
      const app = open(unarchived(1, 2, 3), gone, { kind: "user" }, FAVOURITES);
      const requests = states(app);
      await openAt(0);

      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(requests).toHaveLength(1);
      });
      await fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
      expect(present(archive()).hasAttribute("aria-busy")).toBe(false);
      requests[0]?.resolve();
      await wait(30);

      // Nothing about the first asset's write shows on the second.
      expect(archive()).not.toBeNull();
      expect(viewerStatusText()).toBe("");

      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(requests).toHaveLength(2);
      });
      await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(requests[1]?.signal?.aborted).toBe(true);
      requests[1]?.reject(new DOMException("aborted", "AbortError"));
      await wait(30);
      expect(viewerStatusText()).toBe("");
      await openAt(1);
      expect(archive()).not.toBeNull();
      expect(viewerStatusText()).toBe("");
    });

    // Two months, so other assets stay loaded when the shown one goes.
    const twoMonths = () => [
      asset(1, {
        taken_local: "2026-07-12T10:00:01",
        favourite: true,
        archived: false,
      }),
      asset(2, {
        taken_local: "2026-06-12T10:00:01",
        favourite: true,
        archived: false,
      }),
      asset(3, {
        taken_local: "2026-06-12T10:00:02",
        favourite: true,
        archived: false,
      }),
    ];
    for (const status of [403, 404]) {
      it(
        status === 403
          ? "archive_access_loss_403_closes"
          : "archive_404_closes",
        async () => {
          const app = open(twoMonths(), gone, { kind: "user" }, FAVOURITES);
          await openAt(0);
          app.failNext(status);

          await fireEvent.click(present(archive()));

          await waitFor(() => {
            expect(screen.queryByRole("dialog")).toBeNull();
          });
          expect(
            document.querySelectorAll('[role="option"]').length,
          ).toBeGreaterThan(0);
        },
      );
    }

    it("archive_transient_refresh_failure_keeps_asset", async () => {
      const app = open(twoMonths(), gone, { kind: "user" }, FAVOURITES);
      const dialog = await openAt(0);
      app.failNext(500);

      await fireEvent.click(present(archive()));

      await waitFor(() => {
        expect(
          document.querySelector('[data-month-key="2026-07"]')?.textContent,
        ).toContain("Gone");
      });
      await wait(30);
      expect(screen.queryByRole("dialog")).toBe(dialog);
      expect(unarchive()).not.toBeNull();
    });

    it("favourite_then_unrelated_removal_still_closes_with_archive_present", async () => {
      const app = open(
        twoMonths().map((item) => ({ ...item, favourite: false })),
      );
      await openAt(0);
      expect(archive()).not.toBeNull();
      const release = app.hold();

      await fireEvent.click(heart());
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      await waitFor(() => {
        expect(monthLoaded()).toBe(false);
      });
      release(json({ items: [] }, '"gone"'));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    });

    it("no_archive_for_link_sessions", async () => {
      const app = open(three(), gone, { kind: "link" });
      await openAt(0);

      expect(either()).toBeNull();
      expect(
        app.ctx.calls.api.some((call) => call.includes("/assets/state")),
      ).toBe(false);
    });

    it("archive_keeps_favourite_download_and_live", async () => {
      vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
      vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(
        () => undefined,
      );
      vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(
        () => undefined,
      );
      const created: Blob[] = [];
      Object.defineProperty(URL, "createObjectURL", {
        configurable: true,
        value: (blob: Blob) => {
          created.push(blob);
          return "blob:test";
        },
      });
      Object.defineProperty(URL, "revokeObjectURL", {
        configurable: true,
        value: () => undefined,
      });
      vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(
        () => undefined,
      );
      const app = open(
        [
          asset(1, { has_motion: true, favourite: true, archived: false }),
          asset(2, { favourite: true, archived: false }),
        ],
        gone,
        { kind: "user" },
        FAVOURITES,
      );
      await openAt(0);

      await fireEvent.click(present(archive()));
      await waitFor(() => {
        expect(unarchive()).not.toBeNull();
      });
      await fireEvent.click(
        screen.getByRole("button", { name: "Play Live Photo" }),
      );
      expect(document.querySelector("video")?.getAttribute("src")).toContain(
        "/motion",
      );
      await fireEvent.click(
        screen.getByRole("button", { name: "Download original and motion" }),
      );
      await waitFor(() => {
        expect(created).toHaveLength(2);
      });
      await fireEvent.click(heart());
      await waitFor(() => {
        expect(app.writes).toHaveLength(2);
      });

      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        favourite: false,
      });
      Reflect.deleteProperty(URL, "createObjectURL");
      Reflect.deleteProperty(URL, "revokeObjectURL");
    });
  });

  describe("Archive view", () => {
    const radio = place;
    const ARCHIVE = "/?view=archive";
    const mixed = () => [
      asset(1, { archived: true }),
      asset(2),
      asset(3, { archived: true }),
    ];
    const archivedOnly = (...ns: number[]) =>
      ns.map((n) => asset(n, { favourite: true, archived: true }));
    const lastNavigation = (app: ReturnType<typeof open>) =>
      app.ctx.calls.navigate.at(-1);
    const labelled = () =>
      [...document.querySelectorAll("section[data-month-key]")].map((section) =>
        section.getAttribute("aria-label"),
      );
    async function openAt(index: number) {
      const { options } = await tiles();
      await fireEvent.click(present(options[index]));
      return screen.findByRole("dialog");
    }

    it("archive_view_switch_sets_route", async () => {
      const app = open(mixed());
      await tiles();

      await fireEvent.click(radio("Archive"));

      expect(lastNavigation(app)).toEqual({
        path: "/?view=archive",
        replace: false,
      });
      await waitFor(() => {
        expect(chosen("Archive")).toBe("page");
      });

      await fireEvent.click(radio("Timeline"));

      expect(lastNavigation(app)).toEqual({ path: "/", replace: false });
      await waitFor(() => {
        expect(chosen("Timeline")).toBe("page");
      });
    });

    it("archive_view_switch_keeps_other_query_values", async () => {
      const app = open(
        mixed(),
        gone,
        { kind: "user" },
        "/?kind=video&view=favourites",
      );
      await screen.findByRole("navigation", { name: "Photos sections" });

      await fireEvent.click(radio("Archive"));

      expect(lastNavigation(app)).toEqual({
        path: "/?kind=video&view=archive",
        replace: false,
      });
    });

    it("archive_view_lists_only_archived", async () => {
      const app = open(mixed(), gone, { kind: "user" }, ARCHIVE);

      const { options } = await tiles();

      expect(options.map((option) => option.id)).toEqual([
        `asset-${assetId(1)}`,
        `asset-${assetId(3)}`,
      ]);
      expect(chosen("Archive")).toBe("page");
      expect(app.ctx.calls.api).toContain(
        "GET /api/photos/v1/timeline/buckets?view=archive",
      );
      expect(app.ctx.calls.api).toContain(
        "GET /api/photos/v1/timeline/buckets/2026-07?view=archive",
      );
    });

    it("archive_view_empty_state", async () => {
      open([asset(1), asset(2)], gone, { kind: "user" }, ARCHIVE);

      await screen.findByText("Nothing archived");

      expect(screen.getByText("Archived photos appear here.")).not.toBeNull();
      expect(screen.queryByText("No photos yet")).toBeNull();
      expect(screen.queryByText("No favourites yet")).toBeNull();
    });

    it("unarchive_in_archive_view_advances_or_closes", async () => {
      open(archivedOnly(1, 2, 3), gone, { kind: "user" }, ARCHIVE);
      const dialog = await openAt(1);
      const unarchive = async () => {
        const button = screen.getByRole("button", { name: "Unarchive" });
        button.focus();
        await fireEvent.click(button);
      };
      expect(dialog.textContent).toContain("2 of 3 loaded");

      await unarchive();
      await waitFor(() => {
        expect(dialog.textContent).toContain("2 of 2 loaded");
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(viewerStatus().textContent).toBe("Unarchived");
      await waitFor(() => {
        expect(dialog.contains(document.activeElement)).toBe(true);
      });

      await unarchive();
      await waitFor(() => {
        expect(dialog.textContent).toContain("1 of 1 loaded");
      });

      await unarchive();
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(radio("Archive"));
      });
      expect(screen.getByText("Nothing archived")).not.toBeNull();
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("Unarchived");
      });
    });

    it("unfavourite_in_archive_view_keeps_item", async () => {
      open(archivedOnly(1, 2), gone, { kind: "user" }, ARCHIVE);
      const dialog = await openAt(0);

      await fireEvent.click(screen.getByRole("button", { name: "Favourite" }));

      await waitFor(() => {
        expect(
          screen
            .getByRole("button", { name: "Favourite" })
            .getAttribute("aria-pressed"),
        ).toBe("false");
      });
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(dialog.textContent).toContain("1 of 2 loaded");
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(2);
    });

    it("switching_to_archive_ignores_stale_responses", async () => {
      const app = open(mixed());
      await tiles();
      const releaseList = app.holdList();
      app.emit();
      await waitFor(() => {
        expect(
          app.ctx.calls.api.filter((call) =>
            call.startsWith("GET /api/photos/v1/timeline/buckets?"),
          ).length,
        ).toBeGreaterThan(1);
      });

      await fireEvent.click(radio("Archive"));
      await waitFor(() => {
        expect(labelled()).toEqual(["July 2026 (2 items)"]);
      });
      releaseList(
        json(
          { buckets: [{ key: "2026-07", count: 3, etag: '"late"' }] },
          '"late-list"',
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(labelled()).toEqual(["July 2026 (2 items)"]);
      expect(
        [...document.querySelectorAll('[role="option"]')].map(
          (option) => option.id,
        ),
      ).toEqual([`asset-${assetId(1)}`, `asset-${assetId(3)}`]);
    });

    it("archive_view_resets_scroll_from_deep_timeline", async () => {
      const months = Array.from(
        { length: 24 },
        (_, n) =>
          `${String(2026 - Math.floor(n / 12))}-${String(12 - (n % 12)).padStart(2, "0")}`,
      );
      open(
        months.map((key, n) =>
          asset(n + 1, {
            taken_local: `${key}-12T10:00:01`,
            archived: n === 0,
          }),
        ),
      );
      await tiles();
      const timeline = screen.getByRole("listbox", { name: "Photo timeline" });
      let top = 0;
      Object.defineProperty(timeline, "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });
      top = 5000;
      await fireEvent.scroll(timeline);

      await fireEvent.click(radio("Archive"));

      await waitFor(() => {
        expect(document.querySelectorAll('[role="option"]')).toHaveLength(1);
      });
      const fresh = screen.getByRole("listbox", { name: "Photo timeline" });
      expect(fresh).not.toBe(timeline);
      const described = fresh.getAttribute("aria-activedescendant");
      expect(document.getElementById(described ?? "")).not.toBeNull();
      expect(
        document.querySelector(
          `[data-month-key="${months[0] ?? ""}"] [role="option"]`,
        ),
      ).not.toBeNull();
    });

    it("no_archive_view_for_link_sessions", async () => {
      open(mixed(), gone, { kind: "link" });
      await tiles();

      expect(screen.queryByRole("radio", { name: "Archive" })).toBeNull();
      expect(screen.queryByRole("radiogroup")).toBeNull();
    });
  });

  describe("Selection", () => {
    const selectButton = () => screen.getByRole("button", { name: "Select" });
    const selecting = () =>
      screen.queryByRole("toolbar", { name: "Selection" }) !== null;
    const grid = () => screen.getByRole("listbox", { name: "Photo timeline" });
    const tile = (n: number) => document.getElementById(`asset-${assetId(n)}`);
    const picked = (n: number) => tile(n)?.getAttribute("aria-selected");
    const count = () => pageStatus().textContent;
    const radio = place;
    /** Walks the active tile to the n-th one (from the first) with the arrow keys. */
    async function activate(n: number) {
      grid().focus();
      for (let step = 0; step < n; step++)
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
    }
    async function start(items: readonly Record<string, unknown>[] = three()) {
      const app = open(items);
      await tiles();
      await fireEvent.click(selectButton());
      return app;
    }

    it("select_mode_click_toggles_instead_of_opening", async () => {
      await start();

      await fireEvent.click(present(tile(1)));

      expect(screen.queryByRole("dialog")).toBeNull();
      expect(picked(1)).toBe("true");
      await waitFor(() => {
        expect(count()).toBe("1 selected");
      });
      await fireEvent.click(present(tile(1)));
      expect(picked(1)).toBe("false");
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    it("space_toggles_enter_opens_in_select_mode", async () => {
      await start();
      await activate(1);

      await fireEvent.keyDown(grid(), { key: " " });

      expect(picked(1)).toBe("true");
      expect(screen.queryByRole("dialog")).toBeNull();
      await fireEvent.keyDown(grid(), { key: "Enter" });
      await screen.findByRole("dialog");
      expect(picked(1)).toBe("true");
    });

    it("space_still_opens_outside_select_mode", async () => {
      open(three());
      await tiles();
      await activate(1);

      await fireEvent.keyDown(grid(), { key: " " });

      await screen.findByRole("dialog");
      expect(picked(1)).toBe("false");
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      await fireEvent.click(present(tile(2)));
      await screen.findByRole("dialog");
    });

    it("aria_selected_and_multiselectable_follow_selection", async () => {
      open(three());
      await tiles();
      expect(grid().getAttribute("aria-multiselectable")).toBeNull();
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      expect(
        [...document.querySelectorAll('[role="option"]')].map((o) =>
          o.getAttribute("aria-selected"),
        ),
      ).toEqual(["false", "false", "false"]);

      await fireEvent.click(selectButton());
      expect(selecting()).toBe(true);
      expect(grid().getAttribute("aria-multiselectable")).toBe("true");
      await fireEvent.click(present(tile(2)));

      expect(
        [...document.querySelectorAll('[role="option"]')].map((o) =>
          o.getAttribute("aria-selected"),
        ),
      ).toEqual(["false", "true", "false"]);
      // The grid keeps focus, not the toolbar.
      expect(document.activeElement).toBe(grid());
    });

    it("selection_survives_virtual_scroll", async () => {
      const many = Array.from({ length: 80 }, (_, n) => asset(n + 1));
      open(many);
      await tiles();
      await fireEvent.click(selectButton());
      await fireEvent.click(present(tile(1)));
      let top = 0;
      Object.defineProperty(grid(), "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });

      top = 100000;
      await fireEvent.scroll(grid());
      await waitFor(() => {
        expect(tile(1)).toBeNull();
      });
      top = 0;
      await fireEvent.scroll(grid());

      await waitFor(() => {
        expect(picked(1)).toBe("true");
      });
      expect(count()).toBe("1 selected");
    });

    it("escape_clears_selection_and_exits", async () => {
      await start();
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));
      grid().focus();

      await fireEvent.keyDown(grid(), { key: "Escape" });

      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      expect(picked(1)).toBe("false");
      expect(picked(2)).toBe("false");
      expect(grid().getAttribute("aria-multiselectable")).toBeNull();
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
    });

    it("escape_in_viewer_does_not_clear_selection", async () => {
      await start();
      await fireEvent.click(present(tile(1)));
      await activate(1);
      await fireEvent.keyDown(grid(), { key: "Enter" });
      const dialog = await screen.findByRole("dialog");

      await fireEvent.keyDown(dialog, { key: "Escape" });

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(selecting()).toBe(true);
      expect(picked(1)).toBe("true");
    });

    /** The "0 selected" a member hears on leaving select mode, however many were selected. */
    const zeros = (texts: string[]) =>
      texts.filter((text) => text === "0 selected");

    it("escape_from_empty_select_announces_zero_once", async () => {
      await start();
      grid().focus();
      const record = recordStatus(pageStatus());

      await fireEvent.keyDown(grid(), { key: "Escape" });

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await tick();
      expect(zeros(record.stop())).toHaveLength(1);
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
    });

    it("escape_after_selection_announces_zero_once", async () => {
      await start();
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      grid().focus();
      const record = recordStatus(pageStatus());

      await fireEvent.keyDown(grid(), { key: "Escape" });

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await tick();
      expect(record.stop()).toEqual(["", "0 selected"]);
    });

    it("toggle_off_select_announces_zero_once", async () => {
      await start();
      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(count()).toBe("1 selected");
      });
      const record = recordStatus(pageStatus());

      await fireEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await tick();
      expect(zeros(record.stop())).toHaveLength(1);
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
    });

    it("toggle_off_empty_select_announces_zero_once", async () => {
      await start();
      const record = recordStatus(pageStatus());

      await fireEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await tick();
      expect(zeros(record.stop())).toHaveLength(1);
    });

    it("view_change_from_select_announces_zero_once", async () => {
      await start();
      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(count()).toBe("1 selected");
      });
      const record = recordStatus(pageStatus());

      await fireEvent.click(radio("Favourites"));

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await tick();
      expect(zeros(record.stop())).toHaveLength(1);
    });

    it("no_count_announcement_outside_select_mode", async () => {
      const app = open(three());
      await tiles();
      const record = recordStatus(pageStatus());

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(chosen("Favourites")).toBe("page");
      });
      await fireEvent.click(radio("Timeline"));
      await tiles();
      app.emit();
      await tiles();
      await tick();

      expect(record.stop().filter((text) => text.endsWith("selected"))).toEqual(
        [],
      );
      expect(count()).toBe("");
    });

    it("view_change_clears_selection", async () => {
      await start();
      await fireEvent.click(present(tile(1)));

      await fireEvent.click(radio("Favourites"));

      await waitFor(() => {
        expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      });
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      await fireEvent.click(radio("Timeline"));
      await tiles();
      expect(picked(1)).toBe("false");
    });

    it("refresh_prunes_removed_ids", async () => {
      const app = await start();
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });

      app.replaceItems([asset(1), asset(3)]);

      await waitFor(() => {
        expect(count()).toBe("1 selected");
      });
      expect(picked(1)).toBe("true");
    });

    it("transient_month_failure_keeps_selection", async () => {
      const app = await start();
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });

      app.failNext(503);
      app.replaceItems([...three(), asset(4)]);
      await waitFor(() => {
        expect(screen.queryByRole("option")).toBeNull();
      });

      expect(count()).toBe("2 selected");
      // The month comes back and so does the selection.
      app.emit();
      await waitFor(() => {
        expect(picked(2)).toBe("true");
      });
      expect(count()).toBe("2 selected");
    });

    it("forbidden_month_drops_selection", async () => {
      const app = await start();
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));

      app.failNext(403);
      app.replaceItems(three());

      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
    });

    it("count_status_announces_total", async () => {
      await start();
      const region = pageStatus();
      expect(region.textContent).toBe("");

      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("1 selected");
      });
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("2 selected");
      });

      expect(pageStatus()).toBe(region);
    });

    it("cap_feedback_at_500", async () => {
      const many = Array.from({ length: 501 }, (_, n) => asset(n + 1));
      await start(many);
      grid().focus();
      for (let n = 0; n < 500; n++) {
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
        await fireEvent.keyDown(grid(), { key: " " });
      }
      await waitFor(() => {
        expect(count()).toBe("500 selected");
      });

      await fireEvent.keyDown(grid(), { key: "ArrowRight" });
      await fireEvent.keyDown(grid(), { key: " " });

      await waitFor(() => {
        expect(count()).toBe("You can select up to 500 photos");
      });
      // Nothing was added: taking the tile that is active away leaves 499, not 500 or 501.
      await fireEvent.keyDown(grid(), { key: "ArrowLeft" });
      await fireEvent.keyDown(grid(), { key: " " });
      await waitFor(() => {
        expect(count()).toBe("499 selected");
      });
    }, 30000);

    const MONTHS = ["07", "06", "05", "04", "03"];
    /** Two photos in each of five months, newest first: 1 and 2 in July, 3 and 4 in June, and so on. */
    const fiveMonths = () =>
      MONTHS.flatMap((month, m) =>
        [1, 2].map((k) =>
          asset(m * 2 + k, {
            taken_local: `2026-${month}-12T10:00:0${String(k)}`,
          }),
        ),
      );
    const monthRead = (app: ReturnType<typeof open>, month: string) =>
      app.ctx.calls.api.some((call) =>
        call.startsWith(`GET /api/photos/v1/timeline/buckets/2026-${month}`),
      );
    const MAY = (): Record<string, unknown>[] =>
      [5, 6].map((n, k) =>
        asset(n, { taken_local: `2026-05-12T10:00:0${String(k + 1)}` }),
      );
    const ticked = () =>
      document.querySelectorAll('[role="option"][aria-selected="true"]').length;
    /** Selects photo 1 in select mode, then walks to the last month so that March's tiles show. */
    async function anchorThenEnd(app: ReturnType<typeof open>) {
      await fireEvent.click(present(tile(1)));
      await fireEvent.keyDown(grid(), { key: "End" });
      await waitFor(() => {
        expect(tile(9)).not.toBeNull();
      });
      // May was never read: the grid loads the months around the one it shows.
      expect(monthRead(app, "05")).toBe(false);
    }

    describe("shift_click_after_anchor_lost_keeps_surviving_range", () => {
      const six = () => [1, 2, 3, 4, 5, 6].map((n) => asset(n));

      it("after_a_read_without_the_anchor", async () => {
        const app = await start(six());
        await fireEvent.click(present(tile(6)));
        await fireEvent.click(present(tile(2)));
        await fireEvent.click(present(tile(5)), { shiftKey: true });
        await waitFor(() => {
          expect(count()).toBe("5 selected");
        });

        app.replaceItems(six().filter((_, index) => index !== 1));
        await waitFor(() => {
          expect(count()).toBe("4 selected");
        });
        await fireEvent.click(present(tile(1)), { shiftKey: true });

        await waitFor(() => {
          expect(count()).toBe("5 selected");
        });
        for (const n of [1, 3, 4, 5, 6]) expect(picked(n)).toBe("true");
        expect(tile(2)).toBeNull();
      });

      it("after_a_month_answers_403", async () => {
        const july = [1, 2, 3, 4, 5].map((n) =>
          asset(n, { taken_local: `2026-07-12T10:00:0${String(n)}` }),
        );
        const june = [6, 7].map((n) =>
          asset(n, { taken_local: `2026-06-12T10:00:0${String(n)}` }),
        );
        const app = await start([...july, ...june]);
        await fireEvent.click(present(tile(5)));
        await fireEvent.click(present(tile(6)));
        await fireEvent.click(present(tile(2)), { shiftKey: true });
        await waitFor(() => {
          expect(count()).toBe("5 selected");
        });

        app.failAlways(403, "2026-06");
        app.emit();
        await waitFor(() => {
          expect(count()).toBe("4 selected");
        });
        await fireEvent.click(present(tile(1)), { shiftKey: true });

        await waitFor(() => {
          expect(count()).toBe("5 selected");
        });
        for (const n of [1, 2, 3, 4, 5]) expect(picked(n)).toBe("true");
        expect(tile(6)).toBeNull();
      });
    });

    it("shift_click_selects_range", async () => {
      await start([1, 2, 3, 4, 5].map((n) => asset(n)));
      await fireEvent.click(present(tile(2)));

      await fireEvent.click(present(tile(4)), { shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("3 selected");
      });
      expect([2, 3, 4].map(picked)).toEqual(["true", "true", "true"]);
      expect([1, 5].map(picked)).toEqual(["false", "false"]);
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    it("shift_arrow_extends_range", async () => {
      await start([1, 2, 3, 4, 5].map((n) => asset(n)));
      await activate(1);

      await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });
      await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("3 selected");
      });
      expect([1, 2, 3].map(picked)).toEqual(["true", "true", "true"]);
      expect(picked(4)).toBe("false");
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    it("range_loads_unloaded_months_first", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");

      await fireEvent.click(present(tile(9)), { shiftKey: true });

      // While May is read the grid is busy and nothing is applied.
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });
      expect(count()).toBe("1 selected");
      release(json({ items: MAY() }, '"may"'));
      await waitFor(() => {
        expect(count()).toBe("9 selected");
      });
      expect(monthRead(app, "05")).toBe(true);
      expect(grid().getAttribute("aria-busy")).not.toBe("true");
    });

    it("range_with_failed_month_selects_nothing", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      app.failNext(500, "2026-05");

      await fireEvent.click(present(tile(9)), { shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe(
          "Some months couldn't be loaded; nothing was selected",
        );
      });
      expect(picked(9)).toBe("false");
      expect(grid().getAttribute("aria-busy")).not.toBe("true");
      // Nothing was added: back at the top, the one tile is still the only one selected.
      await fireEvent.keyDown(grid(), { key: "Home" });
      await waitFor(() => {
        expect(picked(1)).toBe("true");
      });
      expect(ticked()).toBe(1);
    });

    it("range_result_ignored_after_view_change", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(ticked()).toBe(0);
      expect(count()).toBe("0 selected");
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
    });

    const box = (month: string) =>
      document.querySelector<HTMLElement>(
        `[data-month-key="2026-${month}"] .month-box`,
      );
    const coverageOf = (month: string) =>
      box(month)?.getAttribute("data-coverage");
    const MONTH_BUTTON = /^Select [A-Z][a-z]+ 20\d\d$/;
    const monthButton = () =>
      screen.getByRole("button", { name: MONTH_BUTTON });
    const jump = async (index: number) => {
      await fireEvent.input(
        screen.getByRole("slider", { name: "Jump to month" }),
        {
          target: { value: String(index) },
        },
      );
    };

    it("select_month_box_mixed_state", async () => {
      await start(fiveMonths());
      expect(coverageOf("07")).toBe("none");

      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(coverageOf("07")).toBe("some");
      });

      await fireEvent.click(present(box("07")));
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      expect(coverageOf("07")).toBe("all");
      expect([1, 2].map(picked)).toEqual(["true", "true"]);

      await fireEvent.click(present(box("07")));
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      expect(coverageOf("07")).toBe("none");
    });

    it("select_month_box_only_in_select_mode", async () => {
      open(fiveMonths());
      await tiles();
      expect(box("07")).toBeNull();
      expect(screen.queryByRole("button", { name: MONTH_BUTTON })).toBeNull();

      await fireEvent.click(selectButton());

      expect(document.querySelectorAll(".month-box")).toHaveLength(5);
      expect(monthButton()).not.toBeNull();
    });

    it("select_month_loads_month_first", async () => {
      const app = await start(fiveMonths());
      expect(monthRead(app, "05")).toBe(false);

      await fireEvent.click(present(box("05")));

      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      expect(monthRead(app, "05")).toBe(true);
      expect(coverageOf("05")).toBe("all");
      expect(ticked()).toBe(2);
    });

    it("listbox_contains_no_tab_stops_besides_itself", async () => {
      await start(fiveMonths());
      await fireEvent.click(present(tile(1)));

      const stops = grid().querySelectorAll(
        'button:not([tabindex="-1"]), input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])',
      );

      expect(stops).toHaveLength(0);
      // What a pointer can reach in a month heading is hidden from assistive technology.
      expect(document.querySelectorAll(".month-box")).toHaveLength(5);
      for (const marker of document.querySelectorAll(".month-box")) {
        expect(marker.getAttribute("aria-hidden")).toBe("true");
        expect(marker.getAttribute("tabindex")).toBe("-1");
      }
    });

    it("failed_month_retry_stays_reachable", async () => {
      const app = await start(fiveMonths());
      await fireEvent.click(present(tile(1)));
      app.failAlways(500, "2026-05", "urn:stube:problem:internal");
      await jump(2);
      const retry = await screen.findByRole("button", { name: "Try again" });
      const reads = () =>
        app.ctx.calls.api.filter((call) =>
          call.startsWith("GET /api/photos/v1/timeline/buckets/2026-05"),
        ).length;
      const before = reads();
      const active = grid().getAttribute("aria-activedescendant");

      // It is a control of the grid's own: a real tab stop, in the accessibility tree, whose keys
      // are its own and neither move nor select tiles.
      expect(retry.getAttribute("tabindex")).not.toBe("-1");
      expect(retry.closest("[aria-hidden='true']")).toBeNull();
      await fireEvent.keyDown(retry, { key: "ArrowRight" });
      await fireEvent.keyDown(retry, { key: " " });
      await fireEvent.keyDown(retry, { key: "Enter" });
      expect(grid().getAttribute("aria-activedescendant")).toBe(active);
      expect(count()).toBe("1 selected");
      expect(screen.queryByRole("dialog")).toBeNull();

      await fireEvent.click(retry);
      await waitFor(() => {
        expect(reads()).toBeGreaterThan(before);
      });
    });

    it("month_button_follows_active_month_and_coverage", async () => {
      await start(fiveMonths());
      expect(monthButton().textContent.trim()).toBe("Select July 2026");
      expect(monthButton().getAttribute("aria-pressed")).toBe("false");

      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(monthButton().getAttribute("aria-pressed")).toBe("mixed");
      });

      await jump(1);
      await waitFor(() => {
        expect(monthButton().textContent.trim()).toBe("Select June 2026");
      });
      expect(monthButton().getAttribute("aria-pressed")).toBe("false");

      await jump(0);
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(monthButton().textContent.trim()).toBe("Select July 2026");
      });
      expect(monthButton().getAttribute("aria-pressed")).toBe("true");
    });

    it("month_button_selects_and_deselects_active_month", async () => {
      await start(fiveMonths());

      await fireEvent.click(monthButton());
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      expect([1, 2].map(picked)).toEqual(["true", "true"]);

      await fireEvent.click(monthButton());
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      expect(monthButton().textContent.trim()).toBe("Select July 2026");
      expect(picked(1)).toBe("false");
    });

    it("month_box_click_returns_focus_to_grid", async () => {
      await start(fiveMonths());
      await activate(1);
      const active = grid().getAttribute("aria-activedescendant");
      expect(active).not.toBeNull();
      // The browser focuses a button that is clicked, whatever its tabindex; the grid takes it back.
      present(box("07")).focus();

      await fireEvent.click(present(box("07")));

      await waitFor(() => {
        expect(coverageOf("07")).toBe("all");
      });
      expect(document.activeElement).toBe(grid());
      expect(grid().getAttribute("aria-activedescendant")).toBe(active);
    });

    it("month_box_mousedown_keeps_focus_where_it_was", async () => {
      await start(fiveMonths());
      grid().focus();

      const proceeded = await fireEvent.mouseDown(present(box("07")));

      expect(proceeded).toBe(false);
      expect(document.activeElement).toBe(grid());
    });

    it("month_state_follows_selection_after_failed_read", async () => {
      const app = await start(fiveMonths());
      app.failAlways(500, "2026-05");

      await fireEvent.click(present(box("05")));

      await waitFor(() => {
        expect(count()).toBe(
          "Some months couldn't be loaded; nothing was selected",
        );
      });
      expect(coverageOf("05")).toBe("none");
      // The header's button, for the active month, says the same.
      await jump(2);
      await waitFor(() => {
        expect(monthButton().textContent.trim()).toBe("Select May 2026");
      });
      await fireEvent.click(monthButton());
      await waitFor(() => {
        expect(monthButton().getAttribute("aria-pressed")).toBe("false");
      });
      expect(coverageOf("05")).toBe("none");
    });

    it("month_state_follows_selection_after_stale_read", async () => {
      const app = await start(fiveMonths());
      const release = app.hold("2026-05");
      await fireEvent.click(present(box("05")));
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      // A newer choice replaces the month that was being read.
      await fireEvent.click(present(tile(1)));
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(coverageOf("05")).toBe("none");
      expect(count()).toBe("1 selected");
      expect(grid().getAttribute("aria-busy")).not.toBe("true");
    });

    it("month_state_follows_selection_after_403", async () => {
      const app = await start(fiveMonths());
      app.failAlways(403, "2026-05");

      await fireEvent.click(present(box("05")));

      await waitFor(() => {
        expect(count()).toBe(
          "Some months couldn't be loaded; nothing was selected",
        );
      });
      expect(coverageOf("05")).toBe("none");
      expect(ticked()).toBe(0);
    });

    it("range_over_cap_refused", async () => {
      const many = Array.from({ length: 501 }, (_, n) => asset(n + 1));
      await start(many);
      await fireEvent.click(present(tile(1)));
      let top = 0;
      Object.defineProperty(grid(), "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });
      // The bottom of the month, wherever its rows put it.
      top =
        Number.parseFloat(
          document.querySelector<HTMLElement>(".month")?.style.height ?? "0",
        ) - 200;
      await fireEvent.scroll(grid());
      await waitFor(() => {
        expect(tile(501)).not.toBeNull();
      });

      await fireEvent.click(present(tile(501)), { shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("You can select up to 500 photos");
      });
      expect(picked(501)).toBe("false");
      top = 0;
      await fireEvent.scroll(grid());
      await waitFor(() => {
        expect(picked(1)).toBe("true");
      });
    });

    it("cap_refusal_keeps_focus_on_month_control", async () => {
      await start(Array.from({ length: 501 }, (_, n) => asset(n + 1)));
      const button = monthButton();
      button.focus();

      await fireEvent.click(button);

      await waitFor(() => {
        expect(count()).toBe("You can select up to 500 photos");
      });
      expect(monthButton()).toBe(button);
      expect(document.activeElement).toBe(button);
      expect(button.getAttribute("aria-pressed")).toBe("false");
    });

    it("escape_from_month_control_focuses_select", async () => {
      await start();
      const button = monthButton();
      button.focus();

      await fireEvent.keyDown(button, { key: "Escape" });

      await waitFor(() => {
        expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(selectButton());
      });
    });

    it("newer_toggle_wins_over_slow_range", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(present(tile(10)));
      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      expect(grid().getAttribute("aria-busy")).not.toBe("true");
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(count()).toBe("2 selected");
      expect(picked(9)).toBe("false");
      expect(picked(10)).toBe("true");
    });

    it("newer_loaded_range_wins_over_slow_range", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(present(tile(7)));
      await fireEvent.click(present(tile(8)), { shiftKey: true });
      await waitFor(() => {
        expect(count()).toBe("3 selected");
      });
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(count()).toBe("3 selected");
      expect(picked(9)).toBe("false");
    });

    it("month_untick_wins_over_slow_range", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      await fireEvent.click(present(box("03")));
      await waitFor(() => {
        expect(count()).toBe("3 selected");
      });
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(present(box("03")));
      await waitFor(() => {
        expect(count()).toBe("1 selected");
      });
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(count()).toBe("1 selected");
      expect(coverageOf("03")).toBe("none");
    });

    it("slow_range_uses_anchor_from_its_start", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      release(json({ items: MAY() }, '"may"'));
      await waitFor(() => {
        expect(count()).toBe("9 selected");
      });
      // The anchor is still where the range began: the next range runs from it too.
      await fireEvent.click(present(tile(10)), { shiftKey: true });
      await waitFor(() => {
        expect(count()).toBe("10 selected");
      });
    });

    it("view_change_during_range_clears_busy", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      });
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      expect(count()).toBe("0 selected");
    });

    it("escape_during_range_announces_zero_once_and_clears_busy", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      const release = app.hold("2026-05");
      await fireEvent.click(present(tile(9)), { shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });
      const record = recordStatus(pageStatus());

      await fireEvent.keyDown(grid(), { key: "Escape" });
      await waitFor(() => {
        expect(count()).toBe("0 selected");
      });
      expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      release(json({ items: MAY() }, '"may"'));
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      expect(selectButton().getAttribute("aria-pressed")).toBe("false");
      expect(count()).toBe("0 selected");
      expect(zeros(record.stop())).toHaveLength(1);
    });

    /**
     * June is no longer allowed, so the grid skips it: the arrow from the last of July reaches the first of
     * May, and the range covers June, which has no items to use.
     */
    async function overFailedJune(app: ReturnType<typeof open>) {
      await activate(2);
      app.failAlways(403, "2026-06");
      app.emit();
      await waitFor(() => {
        expect(
          document
            .querySelector('[data-month-key="2026-06"]')
            ?.getAttribute("data-loaded"),
        ).toBe("false");
      });
      await jump(2);
      await waitFor(() => {
        expect(tile(5)).not.toBeNull();
      });
    }

    it("shift_arrow_without_anchor_failed_load_selects_nothing", async () => {
      const app = await start(fiveMonths());
      await overFailedJune(app);

      await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe(
          "Some months couldn't be loaded; nothing was selected",
        );
      });
      // The tile the member was on is not selected either.
      expect(picked(2)).toBe("false");
      expect(ticked()).toBe(0);
    });

    it("shift_arrow_without_anchor_stale_selects_nothing", async () => {
      const app = await start(fiveMonths());
      await overFailedJune(app);
      const release = app.hold("2026-06");
      await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });
      await waitFor(() => {
        expect(grid().getAttribute("aria-busy")).toBe("true");
      });

      await fireEvent.click(present(tile(7)));
      release(
        json(
          {
            items: [3, 4].map((n, k) =>
              asset(n, { taken_local: `2026-06-12T10:00:0${String(k + 1)}` }),
            ),
          },
          '"june"',
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(count()).toBe("1 selected");
      expect(picked(7)).toBe("true");
      expect(picked(2)).toBe("false");
    });

    it("shift_arrow_without_anchor_over_cap_selects_nothing", async () => {
      // 499 photos in June fill the selection up to the last place but one; July has two more.
      const june = Array.from({ length: 499 }, (_, n) =>
        asset(n + 1, { taken_local: "2026-06-12T10:00:00" }),
      );
      await start([asset(500), asset(501), ...june]);
      await fireEvent.click(present(box("06")));
      await waitFor(() => {
        expect(count()).toBe("499 selected");
      });
      await activate(1);

      await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("You can select up to 500 photos");
      });
      expect([500, 501].map(picked)).toEqual(["false", "false"]);
    }, 30000);

    it("reverse_shift_arrow_shrinks_or_matches_collection", async () => {
      // The shared Collection makes the range from the anchor the selection each time, so going
      // back towards the anchor gives up what the longer range took.
      await start([1, 2, 3, 4, 5].map((n) => asset(n)));
      await activate(1);
      for (let n = 0; n < 3; n++)
        await fireEvent.keyDown(grid(), { key: "ArrowRight", shiftKey: true });
      await waitFor(() => {
        expect(count()).toBe("4 selected");
      });

      for (let n = 0; n < 2; n++)
        await fireEvent.keyDown(grid(), { key: "ArrowLeft", shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("2 selected");
      });
      expect([1, 2, 3, 4].map(picked)).toEqual([
        "true",
        "true",
        "false",
        "false",
      ]);
    });

    it("range_over_revalidating_month_applies_with_current_items", async () => {
      const app = await start(fiveMonths());
      await anchorThenEnd(app);
      // May is read, and then read again while the member selects.
      await jump(2);
      await waitFor(() => {
        expect(monthRead(app, "05")).toBe(true);
      });
      await waitFor(() => {
        expect(tile(9)).not.toBeNull();
      });
      const release = app.hold("2026-05");
      app.emit();
      await waitFor(() => {
        expect(
          app.ctx.calls.api.filter((call) =>
            call.startsWith("GET /api/photos/v1/timeline/buckets/2026-05"),
          ).length,
        ).toBeGreaterThan(1);
      });

      await fireEvent.click(present(tile(9)), { shiftKey: true });

      // No wait for the read in flight, and no failure: May's items are the ones it had.
      await waitFor(() => {
        expect(count()).toBe("9 selected");
      });
      release(json({ items: MAY() }, '"may2"'));
      await new Promise((resolve) => setTimeout(resolve, 30));
      expect(count()).toBe("9 selected");
    });

    it("range_over_unloaded_months_over_cap_refused", async () => {
      // Two photos in July and in June, 498 in May that is not loaded, two in April and in March:
      // from the first to the first of March is 505.
      const may = Array.from({ length: 498 }, (_, n) =>
        asset(n + 5, { taken_local: "2026-05-12T10:00:00" }),
      );
      const pair = (month: string, from: number) =>
        [from, from + 1].map((n) =>
          asset(n, {
            taken_local: `2026-${month}-12T10:00:0${String(n - from + 1)}`,
          }),
        );
      await start([
        ...pair("07", 1),
        ...pair("06", 3),
        ...may,
        ...pair("04", 503),
        ...pair("03", 505),
      ]);
      await fireEvent.click(present(tile(1)));
      await fireEvent.keyDown(grid(), { key: "End" });
      await waitFor(() => {
        expect(tile(505)).not.toBeNull();
      });

      await fireEvent.click(present(tile(505)), { shiftKey: true });

      await waitFor(() => {
        expect(count()).toBe("You can select up to 500 photos");
      });
      expect(picked(505)).toBe("false");
    }, 30000);

    it("no_select_for_link_sessions", async () => {
      open(three(), gone, { kind: "link" });
      await tiles();

      expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
      expect(grid().getAttribute("aria-multiselectable")).toBeNull();
      await fireEvent.click(present(tile(1)));
      await screen.findByRole("dialog");
    });
  });

  describe("Bulk state", () => {
    const radio = place;
    const grid = () => screen.getByRole("listbox", { name: "Photo timeline" });
    const tile = (n: number) => document.getElementById(`asset-${assetId(n)}`);
    const picked = (n: number) => tile(n)?.getAttribute("aria-selected");
    const status = () => pageStatus().textContent;
    /** What the host's notice was last asked to show: a write of the selection that was answered. */
    let opened: ReturnType<typeof open>;
    const told = () => opened.ctx.calls.toast.at(-1)?.message;
    const toolbar = () => screen.queryByRole("toolbar", { name: "Selection" });
    const listReads = (app: ReturnType<typeof open>) =>
      app.ctx.calls.api.filter((call) =>
        call.startsWith("GET /api/photos/v1/timeline/buckets?"),
      ).length;
    /** Opens the timeline in select mode and selects these tiles by click. */
    async function selectTiles(
      items: readonly Record<string, unknown>[],
      pick: readonly number[],
      route = "/",
    ) {
      const app = open(items, gone, { kind: "user" }, route);
      opened = app;
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      for (const n of pick) await fireEvent.click(present(tile(n)));
      return app;
    }
    const plain = (...ns: number[]) => ns.map((n) => asset(n));
    const problem = (
      code: number,
      title: string | undefined,
      type = "about:blank",
    ) =>
      new Response(
        JSON.stringify({
          type,
          ...(title === undefined ? {} : { title }),
          status: code,
        }),
        {
          status: code,
          headers: { "content-type": "application/problem+json" },
        },
      );
    /** Holds every state write until the test answers it. */
    const held = (app: ReturnType<typeof open>) => {
      const answers: ((response: Response) => void)[] = [];
      app.answerState(
        () =>
          new Promise<Response>((resolve) => {
            answers.push(resolve);
          }),
      );
      return answers;
    };
    const updated = (ids: string[], missing: string[] = []) =>
      json(
        {
          results: [
            ...ids.map((id) => ({ id, status: "updated" })),
            ...missing.map((id) => ({ id, status: "not-found" })),
          ],
        },
        '"s"',
      );

    it("bulk_favourite_posts_selected_ids", async () => {
      const app = await selectTiles(plain(1, 2, 3, 4), [1, 3]);
      expect(screen.getByRole("toolbar", { name: "Selection" })).not.toBeNull();

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      expect(app.writes).toHaveLength(1);
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(1).id, asset(3).id],
        favourite: true,
      });
    });

    it("bulk_label_unfavourite_when_all_favourite", async () => {
      const app = await selectTiles(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3),
        ],
        [1, 2],
      );
      expect(action("Unfavourite")).not.toBeNull();
      expect(action("Favourite")).toBeNull();

      await fireEvent.click(present(tile(3)));
      expect(action("Favourite")).not.toBeNull();
      expect(action("Unfavourite")).toBeNull();
      await fireEvent.click(present(tile(3)));
      await fireEvent.click(present(action("Unfavourite")));

      await waitFor(() => {
        expect(told()).toBe("Unfavourited 2 photos");
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(1).id, asset(2).id],
        favourite: false,
      });
    });

    it("mixed_results_summary_counts_not_found", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      app.answerState(() => updated([asset(1).id], [asset(2).id]));

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(told()).toBe("Favourited 1 photo; 1 is no longer available");
      });
    });

    it("forbidden_shows_problem_title", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      app.answerState(() =>
        problem(
          403,
          "You can't change these photos",
          "urn:stube:problem:forbidden",
        ),
      );
      const button = present(action("Favourite"));
      button.focus();

      await fireEvent.click(button);

      await waitFor(() => {
        expect(status()).toBe("You can't change these photos");
      });
      // The selection, the mode and the focus stay.
      expect([1, 2].map(picked)).toEqual(["true", "true"]);
      expect(toolbar()).not.toBeNull();
      expect(document.activeElement).toBe(button);
      expect(button.getAttribute("aria-busy")).toBeNull();
    });

    it("empty_problem_title_uses_fixed_message", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      for (const title of ["", undefined, "  "]) {
        app.answerState(() => problem(500, title));

        await fireEvent.click(present(action("Favourite")));

        await waitFor(() => {
          expect(status()).toBe("The photos couldn't be favourited");
        });
        await waitFor(() => {
          expect(
            present(action("Favourite")).getAttribute("aria-busy"),
          ).toBeNull();
        });
        expect(picked(1)).toBe("true");
        // Say it again: the same message twice is said twice.
        await fireEvent.click(present(tile(1)));
        await fireEvent.click(present(tile(1)));
      }
    });

    it("proxy_json_error_uses_fixed_message", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      // A gateway's answer, not the server's problem: its title is not for the member.
      app.answerState(
        () =>
          new Response(JSON.stringify({ title: "Bad Gateway", status: 502 }), {
            status: 502,
            headers: { "content-type": "application/json" },
          }),
      );

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(status()).toBe("The photos couldn't be favourited");
      });
      expect([1, 2].map(picked)).toEqual(["true", "true"]);
    });

    it("network_failure_keeps_selection_with_message", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      app.answerState(() => Promise.reject(new TypeError("Failed to fetch")));

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(status()).toBe("The photos couldn't be favourited");
      });
      expect([1, 2].map(picked)).toEqual(["true", "true"]);
      expect(toolbar()).not.toBeNull();
      expect(present(action("Favourite")).getAttribute("aria-busy")).toBeNull();
    });

    it("bulk_answer_without_results_keeps_selection_with_message", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      app.answerState(() => json({}, '"s"'));

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(status()).toBe("The photos couldn't be favourited");
      });
      expect([1, 2].map(picked)).toEqual(["true", "true"]);
    });

    it("bulk_actions_serialised_and_busy", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      const answers = held(app);
      const favourite = present(action("Favourite"));
      favourite.focus();

      await fireEvent.click(favourite);

      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      expect(favourite.getAttribute("aria-busy")).toBe("true");
      expect(favourite.getAttribute("aria-disabled")).toBe("true");
      await fireEvent.click(favourite);
      expect(app.writes).toHaveLength(1);
      expect(document.activeElement).toBe(favourite);
      // Choosing tiles stays possible while it runs.
      await fireEvent.click(present(tile(3)));
      expect(picked(3)).toBe("true");

      present(answers[0])(updated([asset(1).id, asset(2).id]));
      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      expect(app.writes).toHaveLength(1);
    });

    it("late_bulk_response_after_view_change_ignored", async () => {
      const app = await selectTiles(plain(1, 2), [1, 2]);
      const answers = held(app);
      await fireEvent.click(present(action("Favourite")));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });

      await fireEvent.click(radio("Favourites"));
      await waitFor(() => {
        expect(status()).toBe("0 selected");
      });
      const reads = listReads(app);
      present(answers[0])(updated([asset(1).id, asset(2).id]));
      await new Promise((resolve) => setTimeout(resolve, 30));

      // No summary, and no read for a write that no longer belongs to this view.
      expect(status()).toBe("0 selected");
      expect(listReads(app)).toBe(reads);
    });

    it("selection_change_during_bulk_keeps_new_ids", async () => {
      const app = await selectTiles(plain(1, 2, 3, 4), [1, 2]);
      const answers = held(app);
      await fireEvent.click(present(action("Favourite")));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      await fireEvent.click(present(tile(3)));
      await fireEvent.click(present(tile(2)));

      present(answers[0])(updated([asset(1).id, asset(2).id]));

      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      // Only what was sent left the selection: tile 3 was chosen meanwhile and stays, tile 2 was
      // let go meanwhile and is not chosen again.
      await waitFor(() => {
        expect([1, 2, 3, 4].map(picked)).toEqual([
          "false",
          "false",
          "true",
          "false",
        ]);
      });
      expect(toolbar()).not.toBeNull();
    });

    it("escape_during_bulk_still_reports_the_result", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      const answers = held(app);
      await fireEvent.click(present(action("Favourite")));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      grid().focus();
      await fireEvent.keyDown(grid(), { key: "Escape" });
      await waitFor(() => {
        expect(status()).toBe("0 selected");
      });
      const reads = listReads(app);

      present(answers[0])(updated([asset(1).id, asset(2).id]));

      // The write happened, so it is said and the list is read again; the mode stays left.
      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      await waitFor(() => {
        expect(listReads(app)).toBeGreaterThan(reads);
      });
      expect(
        screen
          .getByRole("button", { name: "Select" })
          .getAttribute("aria-pressed"),
      ).toBe("false");
    });

    it("success_removes_sent_ids_and_revalidates", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      const reads = listReads(app);

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      expect(toolbar()).toBeNull();
      expect(
        screen
          .getByRole("button", { name: "Select" })
          .getAttribute("aria-pressed"),
      ).toBe("false");
      expect(grid().getAttribute("aria-multiselectable")).toBeNull();
      expect([1, 2].map(picked)).toEqual(["false", "false"]);
      await waitFor(() => {
        expect(listReads(app)).toBeGreaterThan(reads);
      });
      // The photos are favourites now, as the read says.
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(present(tile(1)));
      await waitFor(() => {
        expect(action("Unfavourite")).not.toBeNull();
      });
    });

    it("summary_not_overwritten_by_exit_announcement", async () => {
      await selectTiles(plain(1, 2), [1, 2]);
      const record = recordStatus(pageStatus());

      await fireEvent.click(present(action("Favourite")));

      await waitFor(() => {
        expect(told()).toBe("Favourited 2 photos");
      });
      await new Promise((resolve) => setTimeout(resolve, 30));
      // The summary is the one thing said: neither "0 selected" nor a count follows it.
      expect(record.stop().filter((text) => text !== "")).toEqual([]);
      expect(told()).toBe("Favourited 2 photos");
    });

    it("bulk_archive_label_and_value", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      expect(action("Archive")).not.toBeNull();
      expect(action("Unarchive")).toBeNull();

      await fireEvent.click(present(action("Archive")));

      await waitFor(() => {
        expect(told()).toBe("Archived 2 photos");
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(1).id, asset(2).id],
        archived: true,
      });
    });

    it("bulk_unarchive_in_archive_view", async () => {
      const app = await selectTiles(
        [asset(1, { archived: true }), asset(2, { archived: true })],
        [1, 2],
        "/?view=archive",
      );
      expect(action("Archive")).toBeNull();

      await fireEvent.click(present(action("Unarchive")));

      await waitFor(() => {
        expect(told()).toBe("Unarchived 2 photos");
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(1).id, asset(2).id],
        archived: false,
      });
    });

    it("bulk_archive_hidden_when_archived_unknown", async () => {
      // Favourites mixes archived and not, so without the flag in the list nothing says which.
      const app = open(
        [asset(1, { favourite: true }), asset(2, { favourite: true })],
        gone,
        { kind: "user" },
        "/?view=favourites",
      );
      app.listArchived(false);
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(present(tile(1)));

      expect(toolbar()).not.toBeNull();
      expect(action("Archive")).toBeNull();
      expect(action("Unarchive")).toBeNull();
      expect(action("Unfavourite")).not.toBeNull();
    });

    it("archive_in_timeline_moves_active_to_nearest_unselected_neighbour", async () => {
      await selectTiles(plain(1, 2, 3, 4, 5), [2, 3]);
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(3)}`,
      );

      await fireEvent.click(present(action("Archive")));

      await waitFor(() => {
        expect(told()).toBe("Archived 2 photos");
      });
      await waitFor(() => {
        expect(tile(2)).toBeNull();
      });
      // The tile after the active one that is not selected, and the grid has the focus.
      await waitFor(() => {
        expect(grid().getAttribute("aria-activedescendant")).toBe(
          `asset-${assetId(4)}`,
        );
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(grid());
      });
    });

    it("neighbour_falls_back_to_previous", async () => {
      await selectTiles(plain(1, 2, 3, 4, 5), [4, 5]);
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(5)}`,
      );

      await fireEvent.click(present(action("Archive")));

      await waitFor(() => {
        expect(tile(5)).toBeNull();
      });
      // Nothing unselected follows, so the nearest one before.
      await waitFor(() => {
        expect(grid().getAttribute("aria-activedescendant")).toBe(
          `asset-${assetId(3)}`,
        );
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(grid());
      });
    });

    it("bulk_unfavourite_in_favourites_moves_active_to_nearest_unselected_neighbour", async () => {
      await selectTiles(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3, { favourite: true }),
        ],
        [1, 2],
        "/?view=favourites",
      );

      await fireEvent.click(present(action("Unfavourite")));

      await waitFor(() => {
        expect(told()).toBe("Unfavourited 2 photos");
      });
      await waitFor(() => {
        expect(tile(1)).toBeNull();
      });
      await waitFor(() => {
        expect(grid().getAttribute("aria-activedescendant")).toBe(
          `asset-${assetId(3)}`,
        );
      });
      expect(document.activeElement).toBe(grid());
    });

    it("bulk_unfavourite_in_favourites_falls_back_to_previous", async () => {
      await selectTiles(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3, { favourite: true }),
        ],
        [2, 3],
        "/?view=favourites",
      );
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(3)}`,
      );

      await fireEvent.click(present(action("Unfavourite")));

      await waitFor(() => {
        expect(tile(3)).toBeNull();
      });
      // Nothing unselected follows, so the one before the selection.
      await waitFor(() => {
        expect(grid().getAttribute("aria-activedescendant")).toBe(
          `asset-${assetId(1)}`,
        );
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(grid());
      });
    });

    it("bulk_unfavourite_last_items_focuses_view_radio", async () => {
      await selectTiles(
        [asset(1, { favourite: true }), asset(2, { favourite: true })],
        [1, 2],
        "/?view=favourites",
      );

      await fireEvent.click(present(action("Unfavourite")));

      await waitFor(() => {
        expect(screen.getByText("No favourites yet")).not.toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(radio("Favourites"));
      });
      expect(told()).toBe("Unfavourited 2 photos");
    });

    it("bulk_unarchive_last_items_focuses_view_radio", async () => {
      await selectTiles(
        [asset(1, { archived: true }), asset(2, { archived: true })],
        [1, 2],
        "/?view=archive",
      );

      await fireEvent.click(present(action("Unarchive")));

      await waitFor(() => {
        expect(screen.getByText("Nothing archived")).not.toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(radio("Archive"));
      });
      expect(told()).toBe("Unarchived 2 photos");
    });

    it("bulk_removing_all_focuses_view_radio", async () => {
      await selectTiles(plain(1, 2), [1, 2]);

      await fireEvent.click(present(action("Archive")));

      await waitFor(() => {
        expect(screen.getByText("No photos yet")).not.toBeNull();
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(radio("Timeline"));
      });
      expect(told()).toBe("Archived 2 photos");
    });

    it("archive_in_favourites_keeps_tiles_and_focus", async () => {
      const app = await selectTiles(
        [
          asset(1, { favourite: true }),
          asset(2, { favourite: true }),
          asset(3, { favourite: true }),
        ],
        [1, 2],
        "/?view=favourites",
      );

      await fireEvent.click(present(action("Archive")));

      await waitFor(() => {
        expect(told()).toBe("Archived 2 photos");
      });
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(1).id, asset(2).id],
        archived: true,
      });
      await waitFor(() => {
        expect(listReads(app)).toBeGreaterThan(1);
      });
      // They are still favourites, so they stay where they are, and so does the active tile.
      await waitFor(() => {
        expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
      });
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(2)}`,
      );
      expect(document.activeElement).toBe(grid());
    });

    it("bulk_archive_403_keeps_selection_and_tiles", async () => {
      const app = await selectTiles(plain(1, 2, 3), [1, 2]);
      app.answerState(() =>
        problem(
          403,
          "You can't change these photos",
          "urn:stube:problem:forbidden",
        ),
      );
      const button = present(action("Archive"));
      button.focus();

      await fireEvent.click(button);

      await waitFor(() => {
        expect(status()).toBe("You can't change these photos");
      });
      expect([1, 2, 3].map(picked)).toEqual(["true", "true", "false"]);
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(3);
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(2)}`,
      );
      expect(document.activeElement).toBe(button);
    });

    describe("after the write, while the list is read again", () => {
      /** A bucket list for July with this many photos. */
      const july = (count: number) =>
        json(
          { buckets: [{ key: "2026-07", count, etag: `"n${String(count)}"` }] },
          `"l${String(count)}"`,
        );
      /** Selects 1 and 2 of five, archives them and holds the read that follows. */
      async function archiveWithHeldRefresh() {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [1, 2]);
        const release = app.holdList();
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        await waitFor(() => {
          expect(told()).toBe("Archived 2 photos");
        });
        return { app, release };
      }

      it("second_bulk_during_revalidate_does_not_steal_focus", async () => {
        const { app, release } = await archiveWithHeldRefresh();
        // A second write starts while the first one's list is still being read.
        await fireEvent.click(screen.getByRole("button", { name: "Select" }));
        await fireEvent.click(present(tile(3)));
        const answers = held(app);
        const second = present(action("Archive"));
        second.focus();
        await fireEvent.click(second);
        await waitFor(() => {
          expect(app.writes).toHaveLength(2);
        });

        release(july(3));
        await new Promise((resolve) => setTimeout(resolve, 50));

        expect(document.activeElement).toBe(second);
        expect(second.getAttribute("aria-busy")).toBe("true");
        present(answers[0])(updated([asset(3).id]));
        await waitFor(() => {
          expect(told()).toBe("Archived 1 photo");
        });
      });

      it("focus_moved_to_view_radio_during_revalidate_is_kept", async () => {
        const { release } = await archiveWithHeldRefresh();
        radio("Timeline").focus();

        release(july(3));
        await waitFor(() => {
          expect(tile(1)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 30));

        expect(document.activeElement).toBe(radio("Timeline"));
      });

      it("viewer_opened_during_revalidate_keeps_focus_in_dialog", async () => {
        const { release } = await archiveWithHeldRefresh();
        grid().focus();
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
        await fireEvent.keyDown(grid(), { key: "Enter" });
        const dialog = await screen.findByRole("dialog");
        within(dialog).getByRole("button", { name: "Close" }).focus();

        release(july(3));
        await waitFor(() => {
          expect(tile(1)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 30));

        expect(screen.queryByRole("dialog")).not.toBeNull();
        expect(dialog.contains(document.activeElement)).toBe(true);
      });

      it("selection_change_during_revalidate_skips_neighbour_move", async () => {
        const { release } = await archiveWithHeldRefresh();
        // The member chooses the active tile again before the list is back.
        await fireEvent.click(screen.getByRole("button", { name: "Select" }));
        grid().focus();
        await fireEvent.keyDown(grid(), { key: " " });
        expect(picked(2)).toBe("true");

        release(july(3));
        await waitFor(() => {
          expect(tile(2)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 30));

        expect(grid().getAttribute("aria-activedescendant")).not.toBe(
          `asset-${assetId(3)}`,
        );
      });

      it("failed_month_refresh_after_archive_focuses_grid_not_radio", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [1, 2]);
        // The list still has the month, but reading it fails: the grid has no ready tiles.
        app.failAlways(500, "2026-07");

        await fireEvent.click(present(action("Archive")));

        await waitFor(() => {
          expect(told()).toBe("Archived 2 photos");
        });
        await waitFor(() => {
          expect(screen.queryAllByRole("option")).toHaveLength(0);
        });
        await new Promise((resolve) => setTimeout(resolve, 30));
        expect(document.activeElement).toBe(grid());
        expect(document.activeElement).not.toBe(radio("Timeline"));
      });
    });

    describe("where the active tile goes after tiles leave the view", () => {
      const inMonth = (key: string, ...ns: number[]) =>
        ns.map((n) =>
          asset(n, { taken_local: `${key}-12T10:00:0${String(n % 10)}` }),
        );
      const july = (count: number) =>
        json(
          { buckets: [{ key: "2026-07", count, etag: `"n${String(count)}"` }] },
          `"l${String(count)}"`,
        );
      const active = () => grid().getAttribute("aria-activedescendant");
      /** What the server lists once these are archived, for a write the test answers itself. */
      const archivedOnServer = (
        app: ReturnType<typeof open>,
        ...ns: number[]
      ) => {
        app.setItems(
          plain(1, 2, 3, 4, 5, 6).map((item) =>
            ns.some((n) => asset(n).id === item.id)
              ? { ...item, archived: true }
              : item,
          ),
        );
      };
      const loaded = (key: string) =>
        document
          .querySelector(`[data-month-key="${key}"]`)
          ?.getAttribute("data-loaded") === "true";
      const jumpTo = async (months: readonly string[], index: number) => {
        await fireEvent.input(
          screen.getByRole("slider", { name: "Jump to month" }),
          {
            target: { value: String(index) },
          },
        );
        await waitFor(() => {
          expect(loaded(months[index] ?? "")).toBe(true);
        });
      };

      it("archive_across_unloaded_month_moves_to_next_loaded_neighbour", async () => {
        // July and June are loaded and all of it is selected; May is not read yet.
        const app = await selectTiles(
          [
            ...inMonth("2026-07", 1, 2),
            ...inMonth("2026-06", 3, 4),
            ...inMonth("2026-05", 5, 6),
          ],
          [1, 2, 3, 4],
        );
        expect(loaded("2026-05")).toBe(false);
        expect(active()).toBe(`asset-${assetId(4)}`);

        await fireEvent.click(present(action("Archive")));

        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        await waitFor(() => {
          expect(tile(5)).not.toBeNull();
        });
        // The nearest tile that stays is the first one of May, and the grid has the focus.
        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(5)}`);
        });
        await waitFor(() => {
          expect(document.activeElement).toBe(grid());
        });
      });

      it("archive_last_items_falls_back_to_previous_neighbour", async () => {
        const months = ["2026-07", "2026-06", "2026-05", "2026-04", "2026-03"];
        const app = open([
          ...inMonth("2026-07", 1, 2),
          ...inMonth("2026-06", 3, 4),
          ...inMonth("2026-05", 5, 6),
          ...inMonth("2026-04", 7),
          ...inMonth("2026-03", 8),
        ]);
        await tiles();
        // March and April are read by scrolling there, May between them is not.
        await jumpTo(months, 4);
        expect(loaded("2026-05")).toBe(false);
        await fireEvent.click(screen.getByRole("button", { name: "Select" }));
        await fireEvent.click(present(tile(7)));
        await fireEvent.click(present(tile(8)));
        expect(active()).toBe(`asset-${assetId(8)}`);

        await fireEvent.click(present(action("Archive")));

        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        await waitFor(() => {
          expect(tile(8)).toBeNull();
        });
        // Nothing follows, so the nearest tile before them: the last one of May, not of June.
        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(6)}`);
        });
      });

      it("second_forced_read_during_settle_keeps_unremoved_active", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [1, 2]);
        // The member moves on to a tile the write does not touch.
        grid().focus();
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
        await fireEvent.keyDown(grid(), { key: "ArrowRight" });
        expect(active()).toBe(`asset-${assetId(4)}`);
        const release = app.hold();
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        await waitFor(() => {
          expect(told()).toBe("Archived 2 photos");
        });

        release(
          json(
            {
              items: plain(3, 4, 5).map((item) => ({
                ...item,
                archived: false,
              })),
            },
            '"c3"',
          ),
        );
        // Events arrive one microtask apart, so a second read of the month starts while the write
        // settles and the month is "loading" when the active tile is looked up.
        for (let step = 0; step < 12; step += 1) {
          await Promise.resolve();
          app.emit();
        }
        await waitFor(() => {
          expect(tile(1)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 50));

        expect(active()).toBe(`asset-${assetId(4)}`);
      });

      it("deselect_active_during_post_skips_neighbour_move", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [2, 3]);
        const answers = held(app);
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        // The member takes the active tile out of the selection while the write is out.
        await fireEvent.click(present(tile(3)));
        expect(picked(3)).toBe("false");

        archivedOnServer(app, 2, 3);
        present(answers[0])(updated([asset(2).id, asset(3).id]));
        await waitFor(() => {
          expect(tile(2)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 50));

        expect(active()).not.toBe(`asset-${assetId(4)}`);
      });

      it("selection_change_during_post_detected", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [2, 3]);
        const answers = held(app);
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        // The member leaves select mode while the write is out.
        grid().focus();
        await fireEvent.keyDown(grid(), { key: "Escape" });
        await waitFor(() => {
          expect(
            screen
              .getByRole("button", { name: "Select" })
              .getAttribute("aria-pressed"),
          ).toBe("false");
        });

        archivedOnServer(app, 2, 3);
        present(answers[0])(updated([asset(2).id, asset(3).id]));
        await waitFor(() => {
          expect(tile(2)).toBeNull();
        });
        await new Promise((resolve) => setTimeout(resolve, 50));

        expect(active()).not.toBe(`asset-${assetId(4)}`);
      });

      it("own_cleanup_does_not_block_focus", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5), [2, 3]);
        const answers = held(app);
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });

        archivedOnServer(app, 2, 3);
        present(answers[0])(updated([asset(2).id, asset(3).id]));

        // The write ends select mode itself; that is not a newer choice of the member's.
        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(4)}`);
        });
        expect(
          screen
            .getByRole("button", { name: "Select" })
            .getAttribute("aria-pressed"),
        ).toBe("false");
        await waitFor(() => {
          expect(document.activeElement).toBe(grid());
        });
      });

      it("arrow_to_other_submitted_tile_during_refresh_keeps_newer_navigation", async () => {
        const app = await selectTiles(plain(1, 2, 3, 4, 5, 6), [2, 4]);
        expect(active()).toBe(`asset-${assetId(4)}`);
        const release = app.holdList();
        await fireEvent.click(present(action("Archive")));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        await waitFor(() => {
          expect(told()).toBe("Archived 2 photos");
        });
        // Select mode is over; the member arrows back to the other tile they submitted.
        grid().focus();
        await fireEvent.keyDown(grid(), { key: "ArrowLeft" });
        await fireEvent.keyDown(grid(), { key: "ArrowLeft" });
        expect(active()).toBe(`asset-${assetId(2)}`);

        release(july(4));
        await waitFor(() => {
          expect(tile(2)).toBeNull();
        });
        // The nearest tile that stays after the one the member is on, not after the old position.
        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(3)}`);
        });
      });
    });

    it("no_bulk_for_link_sessions", async () => {
      open(plain(1, 2), gone, { kind: "link" });
      await tiles();

      expect(toolbar()).toBeNull();
      expect(action("Favourite")).toBeNull();
      expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
    });

    it("bulk_actions_absent_outside_select_mode_or_empty", async () => {
      open(plain(1, 2), gone);
      await tiles();
      expect(toolbar()).toBeNull();

      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      expect(
        within(present(toolbar() ?? undefined)).queryByRole("button", {
          name: "Archive",
        }),
      ).toBeNull();

      await fireEvent.click(present(tile(1)));
      expect(toolbar()).not.toBeNull();
      expect(toolbar()?.textContent).toContain("1 selected");

      await fireEvent.click(present(tile(1)));
      expect(
        within(present(toolbar() ?? undefined)).queryByRole("button", {
          name: "Archive",
        }),
      ).toBeNull();
      await fireEvent.click(present(tile(2)));
      expect(toolbar()).not.toBeNull();
      await fireEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );
      expect(toolbar()).toBeNull();
    });
  });

  describe("Favourite", () => {
    const NAME = "Favourite";
    const button = () => screen.queryByRole("button", { name: NAME });
    const next = () =>
      fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));
    const timelineReads = (app: ReturnType<typeof open>) =>
      app.ctx.calls.api.filter((call) =>
        call.startsWith("GET /api/photos/v1/timeline/buckets"),
      );
    const FAILED = "The favourite couldn't be saved";
    const dialogText = () => screen.getByRole("dialog").textContent;

    async function openFirst() {
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      return screen.findByRole("dialog");
    }

    /** Holds each state write until the test settles it. */
    function hold(app: ReturnType<typeof open>) {
      const requests: {
        signal: AbortSignal | undefined;
        resolve: (response: Response) => void;
        reject: (error: unknown) => void;
      }[] = [];
      app.answerState(
        (init) =>
          new Promise<Response>((resolve, reject) => {
            requests.push({
              signal: init?.signal ?? undefined,
              resolve,
              reject,
            });
          }),
      );
      return requests;
    }
    const updated = (n: number) =>
      json({ results: [{ id: asset(n).id, status: "updated" }] }, '"s"');

    it("favourite_toggle_sets_state_for_current_asset", async () => {
      const app = open(three());
      await openFirst();
      await next();
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
      expect(
        app.ctx.calls.api.filter((call) => call.includes("/assets/state")),
      ).toEqual(["POST /api/photos/v1/assets/state"]);
      expect(app.writes).toHaveLength(1);
      expect(app.writes[0]?.body).toEqual({
        assets: [asset(2).id],
        favourite: true,
      });
      expect(app.writes[0]?.init?.method).toBe("POST");
      expect(
        new Headers(app.writes[0]?.init?.headers).get("content-type"),
      ).toBe("application/json");

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(2).id],
        favourite: false,
      });
    });

    it("favourite_pressed_only_after_success", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();

      await fireEvent.click(present(button()));

      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(present(button()).getAttribute("aria-disabled")).toBe("true");
      expect(present(button()).getAttribute("aria-busy")).toBe("true");
      await fireEvent.click(present(button()));
      expect(requests).toHaveLength(1);

      requests[0]?.resolve(updated(1));

      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
      expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      expect(present(button()).hasAttribute("aria-disabled")).toBe(false);
    });

    it("favourite_failure_keeps_state_with_status", async () => {
      const app = open(three());
      await openFirst();
      const failures: (() => Response | Promise<Response>)[] = [
        () => new Response(null, { status: 500 }),
        () => new Response(null, { status: 403 }),
        () => Promise.reject(new TypeError("offline")),
        () =>
          json({ results: [{ id: asset(1).id, status: "not-found" }] }, '"s"'),
      ];

      for (const failure of failures) {
        app.answerState(failure);
        present(button()).focus();
        await fireEvent.click(present(button()));

        await waitFor(() => {
          expect(viewerStatus().textContent).toBe(FAILED);
        });
        expect(present(button()).getAttribute("aria-pressed")).toBe("false");
        expect(document.activeElement).toBe(button());
        expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      }
      await next();
      expect(viewerStatusText()).toBe("");
    });

    it("late_favourite_response_ignored_after_navigation", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();
      await fireEvent.click(present(button()));
      await next();
      expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      const reads = timelineReads(app).length;

      requests[0]?.resolve(updated(1));
      await wait(30);

      // Nothing about the first asset's write shows on the second.
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      expect(viewerStatusText()).toBe("");
      expect(requests[0]?.signal?.aborted).toBe(false);
      // The write did happen, so the timeline is read again, without touching this asset.
      expect(timelineReads(app).length).toBeGreaterThan(reads);
    });

    it("late_favourite_response_ignored_after_close", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();
      await fireEvent.click(present(button()));
      await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      const reads = timelineReads(app).length;
      expect(requests[0]?.signal?.aborted).toBe(true);

      requests[0]?.reject(new DOMException("aborted", "AbortError"));
      await wait(30);
      await openFirst();

      expect(viewerStatusText()).toBe("");
      expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(timelineReads(app)).toHaveLength(reads);
    });

    it("favourite_after_arrowing_across_months_refreshes_changed_month", async () => {
      const months = ["2026-07", "2026-06", "2026-05", "2026-04"];
      const app = open(
        months.map((key, n) =>
          asset(n + 1, { taken_local: `${key}-12T10:00:01` }),
        ),
      );
      await tiles();
      const jump = async (to: number) => {
        await fireEvent.input(
          screen.getByRole("slider", { name: "Jump to month" }),
          {
            target: { value: String(to) },
          },
        );
        await waitFor(() => {
          expect(
            document
              .querySelector(`[data-month-key="${months[to] ?? ""}"]`)
              ?.getAttribute("data-loaded"),
          ).toBe("true");
        });
      };
      // The month three away is loaded by scrolling there, and stays loaded when the member scrolls back.
      await jump(3);
      await jump(0);
      const options = [
        ...document.querySelectorAll<HTMLElement>('[role="option"]'),
      ];
      await fireEvent.click(present(options[0]));
      await screen.findByRole("dialog");
      await next();
      await next();
      await next();
      expect(screen.getByRole("dialog").textContent).toContain("4 of 4 loaded");
      const reads = () =>
        app.ctx.calls.api.filter((call) =>
          call.startsWith("GET /api/photos/v1/timeline/buckets/2026-04"),
        ).length;
      const before = reads();

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(reads()).toBeGreaterThan(before);
      });
      await waitFor(() => {
        expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      });
      await wait(30);
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
    });

    /** The month `2026-07` as the server holds it before the write, for a read that was already running. */
    const stale = (n: number) =>
      json({ items: three().slice(0, n) }, '"stale"');
    const monthReadsAfterWrite = (app: ReturnType<typeof open>) => {
      const calls = app.ctx.calls.api;
      const write = calls.indexOf("POST /api/photos/v1/assets/state");
      return calls
        .slice(write + 1)
        .filter((call) =>
          call.startsWith("GET /api/photos/v1/timeline/buckets/2026-07"),
        );
    };

    it("confirmed_favourite_survives_stale_refresh", async () => {
      const app = open(three());
      // The write is answered `updated`, but the timeline still lists the old value.
      app.answerState(() => updated(1));
      await openFirst();

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
      await waitFor(() => {
        expect(monthReadsAfterWrite(app).length).toBeGreaterThan(0);
      });
      await wait(30);
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(app.writes).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        favourite: false,
      });
      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      });
    });

    it("forced_refresh_does_not_reuse_prewrite_read", async () => {
      const app = open(three());
      await openFirst();
      // A read of the month starts before the member writes, and answers after it.
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(timelineReads(app).length).toBeGreaterThan(2);
      });

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      release(stale(3));

      await waitFor(() => {
        expect(monthReadsAfterWrite(app).length).toBeGreaterThan(0);
      });
      await waitFor(() => {
        expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      });
      await wait(30);
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      expect(dialogText()).toContain("1 of 3 loaded");
    });

    it("failed_refresh_keeps_asset_in_viewer", async () => {
      const app = open(three());
      await openFirst();
      app.failNext(500);

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(
          document.querySelector('[data-month-key="2026-07"]')?.textContent,
        ).toContain("Gone");
      });
      await wait(30);
      expect(screen.queryByRole("dialog")).not.toBeNull();
      expect(dialogText()).toContain("1 of 3 loaded");
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
    });

    it("confirmed_state_is_per_asset", async () => {
      const app = open(three());
      app.answerState(() => updated(1));
      await openFirst();
      const release = app.hold();

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
      await next();
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      await fireEvent.click(
        screen.getByRole("button", { name: "Previous photo" }),
      );
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      release(stale(3));
      await wait(30);

      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      await next();
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      expect(app.writes).toHaveLength(1);
    });

    it("newer_confirmation_survives_older_refresh", async () => {
      const app = open(three());
      await openFirst();
      // The read that follows the first write is held, as is the one after the second.
      const releaseFirst = app.hold();

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(monthReadsAfterWrite(app)).toHaveLength(1);
      });
      expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      const releaseSecond = app.hold();

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(app.writes).toHaveLength(2);
      });
      expect(app.writes[1]?.body).toEqual({
        assets: [asset(1).id],
        favourite: false,
      });
      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("false");
      });

      // The first read answers with the state before the second write.
      releaseFirst(
        json(
          { items: [asset(1, { favourite: true }), asset(2), asset(3)] },
          '"r1"',
        ),
      );
      await waitFor(() => {
        expect(monthReadsAfterWrite(app)).toHaveLength(2);
      });
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");

      releaseSecond(json({ items: three() }, '"r2"'));
      await waitFor(() => {
        expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      });
      await wait(0);
      expect(present(button()).getAttribute("aria-pressed")).toBe("false");

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(app.writes).toHaveLength(3);
      });
      expect(app.writes[2]?.body).toEqual({
        assets: [asset(1).id],
        favourite: true,
      });
    });

    it("favourite_triggers_revalidation", async () => {
      const app = open(three());
      await openFirst();
      const before = timelineReads(app).length;

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(timelineReads(app).length).toBeGreaterThan(before);
      });
      const calls = app.ctx.calls.api;
      const write = calls.indexOf("POST /api/photos/v1/assets/state");
      expect(
        calls
          .slice(write + 1)
          .some((call) =>
            call.startsWith("GET /api/photos/v1/timeline/buckets"),
          ),
      ).toBe(true);
      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
    });

    it("no_favourite_for_link_sessions", async () => {
      const app = open(three(), gone, { kind: "link" });
      await openFirst();

      expect(button()).toBeNull();
      await next();
      expect(button()).toBeNull();
      expect(
        app.ctx.calls.api.some((call) => call.includes("/assets/state")),
      ).toBe(false);
    });

    it("favourite_keeps_download_and_live_working", async () => {
      vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue(undefined);
      vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(
        () => undefined,
      );
      vi.spyOn(HTMLMediaElement.prototype, "load").mockImplementation(
        () => undefined,
      );
      const created: Blob[] = [];
      Object.defineProperty(URL, "createObjectURL", {
        configurable: true,
        value: (blob: Blob) => {
          created.push(blob);
          return "blob:test";
        },
      });
      Object.defineProperty(URL, "revokeObjectURL", {
        configurable: true,
        value: () => undefined,
      });
      vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(
        () => undefined,
      );
      const app = open([asset(1, { has_motion: true }), asset(2)]);
      await openFirst();

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(present(button()).getAttribute("aria-pressed")).toBe("true");
      });
      await fireEvent.click(
        screen.getByRole("button", { name: "Play Live Photo" }),
      );
      expect(document.querySelector("video")?.getAttribute("src")).toContain(
        "/motion",
      );
      await fireEvent.click(
        screen.getByRole("button", { name: "Download original and motion" }),
      );

      await waitFor(() => {
        expect(created).toHaveLength(2);
      });
      expect(app.writes).toHaveLength(1);
      Reflect.deleteProperty(URL, "createObjectURL");
      Reflect.deleteProperty(URL, "revokeObjectURL");
    });
  });

  describe("Download original", () => {
    const NAME = "Download original";
    const button = () => screen.queryByRole("button", { name: NAME });
    const originalOf = (n: number) => `/assets/${assetId(n)}/original`;
    const originalCalls = (app: ReturnType<typeof open>) =>
      app.ctx.calls.api.filter((call) => call.includes("/original"));
    const next = () =>
      fireEvent.click(screen.getByRole("button", { name: "Next photo" }));
    const previous = () =>
      fireEvent.click(screen.getByRole("button", { name: "Previous photo" }));
    const wait = (ms: number) =>
      new Promise((resolve) => setTimeout(resolve, ms));

    /** Records what the page hands the browser as a download. */
    const saves: { name: string; blob: Blob }[] = [];
    let created = 0;
    beforeEach(() => {
      let last: Blob | undefined;
      created = 0;
      Object.defineProperty(URL, "createObjectURL", {
        configurable: true,
        value: (blob: Blob) => {
          created++;
          last = blob;
          return "blob:test";
        },
      });
      Object.defineProperty(URL, "revokeObjectURL", {
        configurable: true,
        value: () => undefined,
      });
      vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(
        function (this: HTMLAnchorElement) {
          if (last) saves.push({ name: this.download, blob: last });
        },
      );
    });
    afterEach(() => {
      saves.length = 0;
      vi.restoreAllMocks();
      Reflect.deleteProperty(URL, "createObjectURL");
      Reflect.deleteProperty(URL, "revokeObjectURL");
    });

    async function openFirst() {
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      return screen.findByRole("dialog");
    }

    it("download_original_fetches_only_on_click", async () => {
      const app = open(three());
      const dialog = await openFirst();

      expect(present(button()).tagName).toBe("BUTTON");
      expect(
        dialog.querySelector('a[href*="/original"], [download]'),
      ).toBeNull();
      await next();
      await previous();
      await wait(20);
      expect(originalCalls(app)).toEqual([]);

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(saves).toHaveLength(1);
      });
      expect(originalCalls(app)).toEqual([
        `GET /api/photos/v1${originalOf(1)}?v=v1`,
      ]);
    });

    it("download_original_follows_navigation", async () => {
      const app = open(three());
      await openFirst();
      await next();

      await fireEvent.click(present(button()));

      await waitFor(() => {
        expect(saves).toHaveLength(1);
      });
      expect(originalCalls(app)).toEqual([
        `GET /api/photos/v1${originalOf(2)}?v=v1`,
      ]);
    });

    it("download_original_saves_with_server_filename", async () => {
      const app = open(three());
      await openFirst();
      const cases: [string, string][] = [
        [
          `attachment; filename*=UTF-8''Caf%C3%A9%20%E2%82%AC.jpg`,
          "Café €.jpg",
        ],
        [
          `attachment; filename="IMG 7.jpg"; filename*=UTF-8''IMG%207.jpg`,
          "IMG 7.jpg",
        ],
        ['inline; filename="plain.jpg"', "plain.jpg"],
        ['attachment; filename="../../etc/passwd"', "....etcpasswd"],
        [`attachment; filename*=UTF-8''..%2F..%5Cevil.jpg`, "....evil.jpg"],
        ["attachment", assetId(1)],
      ];

      for (const [disposition, name] of cases) {
        app.answerOriginal(
          () =>
            new Response("bytes", {
              headers: { "content-disposition": disposition },
            }),
        );
        saves.length = 0;
        await fireEvent.click(present(button()));
        await waitFor(() => {
          expect(saves).toHaveLength(1);
        });
        expect(saves[0]?.name, disposition).toBe(name);
        expect(saves[0]?.blob.size).toBe(5);
        await waitFor(() => {
          expect(present(button()).hasAttribute("aria-busy")).toBe(false);
        });
      }
    });

    it("download_original_failure_shows_status_and_keeps_focus", async () => {
      const app = open(three());
      const dialog = await openFirst();
      const failures: (() => Response | Promise<Response>)[] = [
        () => new Response(null, { status: 404 }),
        () => new Response(null, { status: 403 }),
        () => Promise.reject(new TypeError("offline")),
      ];

      for (const failure of failures) {
        app.answerOriginal(failure);
        present(button()).focus();
        await fireEvent.click(present(button()));

        await waitFor(() => {
          expect(viewerStatus().textContent).toBe(
            "The original couldn't be downloaded",
          );
        });
        expect(document.activeElement).toBe(button());
        expect(saves).toEqual([]);
        expect(screen.queryByRole("dialog")).toBe(dialog);
        await waitFor(() => {
          expect(present(button()).hasAttribute("aria-busy")).toBe(false);
        });
      }
      await next();
      expect(viewerStatusText()).toBe("");
    });

    it("download_original_survives_navigation_and_aborts_on_unmount", async () => {
      const app = open(three());
      let release!: (response: Response) => void;
      const signals: AbortSignal[] = [];
      app.answerOriginal((init) => {
        if (init?.signal) signals.push(init.signal);
        return new Promise<Response>((resolve) => {
          release = resolve;
        });
      });
      await openFirst();

      await fireEvent.click(present(button()));
      expect(present(button()).getAttribute("aria-busy")).toBe("true");
      await fireEvent.click(present(button()));
      expect(originalCalls(app)).toHaveLength(1);
      await next();
      expect(button()?.hasAttribute("aria-busy")).toBe(false);
      release(
        new Response("late", {
          headers: { "content-disposition": 'attachment; filename="one.jpg"' },
        }),
      );

      await waitFor(() => {
        expect(saves.map((save) => save.name)).toEqual(["one.jpg"]);
      });
      expect(viewerStatusText()).toBe("");
      expect(signals[0]?.aborted).toBe(false);

      app.answerOriginal((init) => {
        if (init?.signal) signals.push(init.signal);
        return new Promise<Response>(() => undefined);
      });
      await fireEvent.click(present(button()));
      expect(originalCalls(app)).toHaveLength(2);
      mounted.pop()?.();
      await waitFor(() => {
        expect(signals[1]?.aborted).toBe(true);
      });
      expect(saves).toHaveLength(1);
    });

    /** Holds each `/original` request open until the test settles it. */
    function hold(app: ReturnType<typeof open>) {
      const requests: {
        signal: AbortSignal | undefined;
        resolve: (response: Response) => void;
        reject: (error: unknown) => void;
      }[] = [];
      app.answerOriginal(
        (init) =>
          new Promise<Response>((resolve, reject) => {
            requests.push({
              signal: init?.signal ?? undefined,
              resolve,
              reject,
            });
          }),
      );
      return requests;
    }
    const named = (name: string) =>
      new Response("late", {
        headers: { "content-disposition": `attachment; filename="${name}"` },
      });
    const closeWith = async (how: string) => {
      if (how === "Escape")
        await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
      else await fireEvent.click(screen.getByRole("button", { name: "Close" }));
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    };

    it.each(["Escape", "Close"])(
      "close_cancels_download_without_unmount (%s)",
      async (how) => {
        const app = open(three());
        const requests = hold(app);
        await openFirst();
        await fireEvent.click(present(button()));
        expect(requests[0]?.signal?.aborted).toBe(false);

        await closeWith(how);

        expect(requests[0]?.signal?.aborted).toBe(true);
        requests[0]?.resolve(named("late.jpg"));
        await wait(30);
        expect(created).toBe(0);
        expect(saves).toEqual([]);
      },
    );

    it("late_rejection_after_close_leaves_no_error_on_reopen", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();
      await fireEvent.click(present(button()));
      await closeWith("Escape");

      requests[0]?.reject(new TypeError("offline"));
      await wait(30);
      await openFirst();

      expect(viewerStatusText()).toBe("");
      expect(button()?.hasAttribute("aria-busy")).toBe(false);
    });

    it("reopen_same_asset_new_download_keeps_its_busy_state", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();
      await fireEvent.click(present(button()));
      await closeWith("Escape");
      await openFirst();
      expect(button()?.hasAttribute("aria-busy")).toBe(false);
      await fireEvent.click(present(button()));
      expect(requests).toHaveLength(2);
      expect(present(button()).getAttribute("aria-busy")).toBe("true");

      requests[0]?.resolve(named("first.jpg"));
      await wait(30);

      expect(present(button()).getAttribute("aria-busy")).toBe("true");
      expect(saves).toEqual([]);
      // A repeat press while the second download runs is still ignored.
      await fireEvent.click(present(button()));
      expect(requests).toHaveLength(2);

      requests[1]?.resolve(named("second.jpg"));

      await waitFor(() => {
        expect(saves.map((save) => save.name)).toEqual(["second.jpg"]);
      });
      await waitFor(() => {
        expect(present(button()).hasAttribute("aria-busy")).toBe(false);
      });
      expect(viewerStatusText()).toBe("");
    });

    it("navigation_keeps_download_running", async () => {
      const app = open(three());
      const requests = hold(app);
      await openFirst();
      await fireEvent.click(present(button()));

      await next();

      expect(requests[0]?.signal?.aborted).toBe(false);
      expect(button()?.hasAttribute("aria-busy")).toBe(false);
      requests[0]?.resolve(named("one.jpg"));
      await waitFor(() => {
        expect(saves.map((save) => save.name)).toEqual(["one.jpg"]);
      });
      expect(button()?.hasAttribute("aria-busy")).toBe(false);
      expect(viewerStatusText()).toBe("");
    });

    it("download_original_absent_for_link_sessions", async () => {
      const app = open(three(), gone, { kind: "link" });
      const dialog = await openFirst();

      expect(button()).toBeNull();
      expect(
        dialog.querySelector('a[href*="/original"], [download]'),
      ).toBeNull();
      await next();
      expect(
        document.querySelector('a[href*="/original"], [download]'),
      ).toBeNull();
      expect(originalCalls(app)).toEqual([]);
    });

    it("root_download_follows_session_kind", async () => {
      open(three());
      await openFirst();
      expect(button()).not.toBeNull();

      mounted.pop()?.();
      document.body.replaceChildren();
      open(three(), gone, { kind: "link" });
      await openFirst();

      expect(button()).toBeNull();
    });

    it("download_original_for_videos_and_live_photos", async () => {
      const app = open([
        asset(1, { kind: "video", duration_ms: 5_000 }),
        asset(2, { has_motion: true }),
      ]);
      await openFirst();

      await fireEvent.click(present(button()));
      await waitFor(() => {
        expect(saves).toHaveLength(1);
      });
      await next();
      await fireEvent.click(
        screen.getByRole("button", { name: "Download original and motion" }),
      );
      await waitFor(() => {
        expect(saves).toHaveLength(3);
      });

      expect(originalCalls(app)).toEqual([
        `GET /api/photos/v1${originalOf(1)}?v=v1`,
        `GET /api/photos/v1${originalOf(2)}?v=v1`,
      ]);
      expect(
        app.ctx.calls.api.filter((call) => call.includes("/motion")),
      ).toEqual([`GET /api/photos/v1/assets/${assetId(2)}/motion`]);
      expect(document.querySelector('a[href*="/motion"]')).toBeNull();
    });

    it("download_of_a_live_photo_saves_the_still_and_its_clip", async () => {
      const app = open([asset(1, { has_motion: true })]);
      app.answerOriginal(
        () =>
          new Response("still-bytes", {
            headers: {
              "content-disposition": `attachment; filename*=UTF-8''IMG_0100.heic`,
            },
          }),
      );
      await openFirst();

      await fireEvent.click(
        screen.getByRole("button", { name: "Download original and motion" }),
      );
      await waitFor(() => {
        expect(saves).toHaveLength(2);
      });

      expect(saves.map((save) => save.name)).toEqual([
        "IMG_0100.heic",
        "IMG_0100.mov",
      ]);
      expect(saves.map((save) => save.blob.size)).toEqual([
        "still-bytes".length,
        "clip-bytes".length,
      ]);
      expect(viewerStatus().textContent).toBe("");
    });

    for (const status of [404, 403]) {
      it(`download_of_a_live_photo_without_its_clip_${String(status)}_saves_the_still_and_says_so`, async () => {
        const app = open([asset(1, { has_motion: true })]);
        app.answerMotion(() => new Response(null, { status }));
        await openFirst();

        await fireEvent.click(
          screen.getByRole("button", { name: "Download original and motion" }),
        );
        await waitFor(() => {
          expect(saves).toHaveLength(1);
        });

        expect(saves[0]?.name).toBe("IMG_0001.jpg");
        await waitFor(() => {
          expect(viewerStatus().textContent).toBe(
            "Downloaded without the motion clip, which isn't available",
          );
        });
      });
    }

    const clipFailures: [string, () => Response | Promise<Response>][] = [
      ["503", () => new Response(null, { status: 503 })],
      ["a lost connection", () => Promise.reject(new TypeError("offline"))],
    ];
    for (const [name, failure] of clipFailures) {
      it(`download_of_a_live_photo_whose_clip_fails_with_${name.replaceAll(" ", "_")}_saves_nothing`, async () => {
        const app = open([asset(1, { has_motion: true })]);
        app.answerMotion(failure);
        await openFirst();

        await fireEvent.click(
          screen.getByRole("button", { name: "Download original and motion" }),
        );

        await waitFor(() => {
          expect(viewerStatus().textContent).toBe(
            "The original couldn't be downloaded",
          );
        });
        expect(saves).toEqual([]);
      });
    }

    it("heic_zoom_failure_still_offers_download", async () => {
      open(three());
      const dialog = await openFirst();
      await fireEvent.click(screen.getByRole("button", { name: "Zoom" }));
      await fireEvent.error(present(dialog.querySelector("img.original")));

      await waitFor(() => {
        expect(viewerStatus().textContent).toBe(
          "The original can't be shown here; showing the preview",
        );
      });
      expect(dialog.querySelector("img.preview")).not.toBeNull();
      expect(button()).not.toBeNull();
    });

    it("download_original_keeps_arrow_navigation", async () => {
      open(three());
      const dialog = await openFirst();
      present(button()).focus();
      expect(document.activeElement).toBe(button());

      await fireEvent.keyDown(present(button()), { key: "ArrowRight" });

      expect(dialog.textContent).toContain("2 of 3 loaded");
      expect(button()).not.toBeNull();
    });
  });

  it("end_button_keeps_focus_at_last_photo", async () => {
    open(three());
    const { options } = await tiles();
    await fireEvent.click(present(options[1]));
    const next = screen.getByRole("button", { name: "Next photo" });
    next.focus();

    await fireEvent.click(next);
    await fireEvent.click(next);

    expect(document.activeElement).toBe(next);
    expect(next.getAttribute("aria-disabled")).toBe("true");
    expect(next.hasAttribute("disabled")).toBe(false);
  });

  it("viewer_stays_open_while_month_refreshes_unchanged", async () => {
    const app = open(three());
    const { listbox, options } = await tiles();
    await fireEvent.click(present(options[1]));
    const dialog = await screen.findByRole("dialog");
    const answer = app.hold();

    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(monthLoaded()).toBe(false);
    });
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(dialog.textContent).toContain("2 of 3 loaded");
    expectActiveDescendantRendered(listbox);
    answer(new Response(null, { status: 304 }));
    await waitFor(() => {
      expect(monthLoaded()).toBe(true);
    });
    expect(screen.queryByRole("dialog")).toBe(dialog);
    expect(dialog.textContent).toContain("2 of 3 loaded");
  });

  it("viewer_stays_open_on_unrelated_asset_event", async () => {
    const app = open(three());
    const { options } = await tiles();
    await fireEvent.click(present(options[1]));
    const dialog = await screen.findByRole("dialog");

    app.replaceItems([...three(), asset(4)]);

    await waitFor(() => {
      expect(dialog.textContent).toContain("2 of 4 loaded");
    });
    expect(screen.queryByRole("dialog")).toBe(dialog);
  });

  it("viewer_closes_when_shown_asset_disappears", async () => {
    const app = open(three());
    const { listbox, options } = await tiles();
    await fireEvent.click(present(options[1]));
    await screen.findByRole("dialog");
    const answer = app.hold();
    app.replaceItems([asset(1), asset(3)]);
    await waitFor(() => {
      expect(monthLoaded()).toBe(false);
    });
    expect(screen.queryByRole("dialog")).not.toBeNull();

    answer(json({ items: [asset(1), asset(3)] }, '"c2"'));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(listbox);
    expectActiveDescendantRendered(listbox);
    expect(listbox.getAttribute("aria-activedescendant")).not.toBe(
      `asset-${assetId(2)}`,
    );
  });

  for (const status of [404, 403]) {
    it(`viewer_closes_when_month_refresh_${String(status)}s`, async () => {
      const app = open(three());
      const { listbox, options } = await tiles();
      await fireEvent.click(present(options[1]));
      await screen.findByRole("dialog");
      app.failNext(status);
      app.emit();

      // The month is gone or no longer allowed: its items go, and with them the shown asset.
      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(
        document.querySelector('[data-month-key="2026-07"]')?.textContent,
      ).toContain("Gone");
      expect(document.querySelectorAll('[role="option"]')).toHaveLength(0);
      expect(document.activeElement).toBe(listbox);
    });
  }

  describe("viewer_stays_when_month_refresh_fails", () => {
    const cases: [string, (app: ReturnType<typeof open>) => void, string][] = [
      [
        "500",
        (app) => {
          app.failNext(500);
        },
        "Gone",
      ],
      [
        "network_rejection",
        (app) => {
          app.rejectNext();
        },
        "The month could not be loaded",
      ],
    ];
    for (const [name, fail, title] of cases) {
      it(name, async () => {
        const app = open(three());
        const { options } = await tiles();
        await fireEvent.click(present(options[1]));
        const dialog = await screen.findByRole("dialog");
        fail(app);
        app.replaceItems([...three(), asset(4)]);

        await waitFor(() => {
          expect(
            document.querySelector('[data-month-key="2026-07"]')?.textContent,
          ).toContain(title);
        });
        // A failure that may pass removes nothing: the asset stays, and so does the viewer.
        expect(screen.queryByRole("dialog")).toBe(dialog);
        expect(dialog.textContent).toContain("2 of 3 loaded");
      });
    }
  });

  describe("Phone grid", () => {
    const grid = () => screen.getByRole("listbox", { name: "Photo timeline" });
    const tile = (n: number) => document.getElementById(`asset-${assetId(n)}`);
    const active = () => grid().getAttribute("aria-activedescendant");
    /** The container is this wide from now on; a resize event tells the grid. */
    const widen = async (width: number) => {
      Object.defineProperty(HTMLElement.prototype, "clientWidth", {
        configurable: true,
        get: () => width,
      });
      window.dispatchEvent(new Event("resize"));
      await tick();
    };
    const many = (count: number) =>
      Array.from({ length: count }, (_, n) =>
        asset(n + 1, {
          taken_local: `2026-07-12T10:00:${String(n % 60).padStart(2, "0")}`,
        }),
      );
    async function onPhone(count = 12, width = 390) {
      const app = open(many(count));
      await widen(width);
      await tiles();
      await waitFor(() => {
        expect(
          document
            .querySelector('[data-month-key="2026-07"]')
            ?.getAttribute("data-loaded"),
        ).toBe("true");
      });
      return app;
    }

    it("arrow_down_moves_by_phone_columns", async () => {
      await onPhone();
      grid().focus();
      await fireEvent.keyDown(grid(), { key: "ArrowRight" });
      expect(active()).toBe(`asset-${assetId(1)}`);

      await fireEvent.keyDown(grid(), { key: "ArrowDown" });

      expect(active()).toBe(`asset-${assetId(4)}`);
      await fireEvent.keyDown(grid(), { key: "ArrowUp" });
      expect(active()).toBe(`asset-${assetId(1)}`);
    });

    it("shift_arrow_range_uses_phone_columns", async () => {
      await onPhone();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(present(tile(1)));
      grid().focus();

      await fireEvent.keyDown(grid(), { key: "ArrowDown", shiftKey: true });

      await waitFor(() => {
        expect(pageStatus().textContent).toBe("4 selected");
      });
      expect(
        [1, 2, 3, 4, 5].map((n) => tile(n)?.getAttribute("aria-selected")),
      ).toEqual(["true", "true", "true", "true", "false"]);
    });

    /** A scroller whose position the test sets and reads, kept inside the content as a browser does. */
    function scrollable(timeline: HTMLElement) {
      const state = { top: 0 };
      const furthest = () => {
        const content = [
          ...timeline.querySelectorAll<HTMLElement>(".month"),
        ].reduce(
          (sum, month) => sum + Number.parseFloat(month.style.height),
          0,
        );
        return Math.max(0, content - 600);
      };
      Object.defineProperty(timeline, "scrollTop", {
        configurable: true,
        get: () => {
          state.top = Math.min(state.top, furthest());
          return state.top;
        },
        set: (value: number) => {
          state.top = Math.min(Math.max(0, value), furthest());
        },
      });
      return state;
    }

    it("resize_keeps_month_fraction_when_active_offscreen", async () => {
      await onPhone(240, 960);
      const timeline = grid();
      const scroll = scrollable(timeline);
      timeline.focus();
      // The active tile is the first one, then the member scrolls away from it.
      await fireEvent.keyDown(timeline, { key: "ArrowRight" });
      expect(active()).toBe(`asset-${assetId(1)}`);
      // 240 photos in five columns of 192 px under a 64 px header.
      const before = 64 + 48 * 192;
      scroll.top = before * 0.4;
      await fireEvent.scroll(timeline);

      await widen(390);

      // Three columns of 130 px: the same part of the month is in view, and the first tile is not.
      const after = 64 + 80 * 130;
      await waitFor(() => {
        expect(scroll.top / after).toBeCloseTo(0.4, 1);
      });
      expect(scroll.top).toBeGreaterThan(1000);
      expect(document.getElementById(`asset-${assetId(1)}`)).toBeNull();
    });

    it("hidden_timeline_keeps_position_when_shown_again", async () => {
      await onPhone(240, 390);
      const timeline = grid();
      const scroll = scrollable(timeline);
      timeline.focus();
      await fireEvent.keyDown(timeline, { key: "ArrowRight" });
      for (let step = 0; step < 70; step += 1)
        await fireEvent.keyDown(timeline, { key: "ArrowDown" });
      await fireEvent.scroll(timeline);
      const where = scroll.top;
      const activeBefore = active();
      expect(where).toBeGreaterThan(5000);
      const month = () => {
        const section = document.querySelector<HTMLElement>(
          '[data-month-key="2026-07"]',
        );
        if (!section) throw new Error("the month is not rendered");
        return section;
      };
      const monthHeight = month().style.height;

      // Hidden (a minimised window, display: none) the scroller measures nothing at all.
      Object.defineProperty(HTMLElement.prototype, "clientHeight", {
        configurable: true,
        get: () => 0,
      });
      await widen(0);
      await tick();
      // Nothing was measured, so nothing moves: the grid keeps its geometry and its place.
      expect(month().style.height).toBe(monthHeight);
      expect(scroll.top).toBe(where);
      Object.defineProperty(HTMLElement.prototype, "clientHeight", {
        configurable: true,
        get: heightOf,
      });
      await widen(390);

      await waitFor(() => {
        expect(document.getElementById(active() ?? "")).not.toBeNull();
      });
      expect(scroll.top).toBe(where);
      expect(active()).toBe(activeBefore);
      expect(document.getElementById(active() ?? "")?.style.height).toMatch(
        /^127\./,
      );
      expect(document.getElementById(active() ?? "")?.style.width).toMatch(
        /^32\./,
      );
    });

    describe("Phone scrubber", () => {
      const slider = () =>
        screen.getByRole<HTMLInputElement>("slider", { name: "Jump to month" });
      /** One photo in each of 20 months, the newest first in the list: index 0 is 2025-12. */
      const months = () =>
        Array.from({ length: 20 }, (_, n) => {
          const year = 2025 - Math.floor(n / 12);
          const month = 12 - (n % 12);
          return asset(n + 1, {
            taken_local: `${String(year)}-${String(month).padStart(2, "0")}-12T10:00:00`,
          });
        });
      const keyOf = (index: number) => {
        const year = 2025 - Math.floor(index / 12);
        return `${String(year)}-${String(12 - (index % 12)).padStart(2, "0")}`;
      };
      const monthRequests = (app: ReturnType<typeof open>) =>
        app.ctx.calls.api
          .map((call) => /timeline\/buckets\/(\d{4}-\d{2})/.exec(call)?.[1])
          .filter((key): key is string => key !== undefined);
      async function onPhoneMonths(width = 390) {
        const app = open(months());
        await widen(width);
        await waitFor(() => {
          expect(slider().max).toBe("19");
        });
        await waitFor(() => {
          expect(monthRequests(app)).toContain(keyOf(1));
        });
        return app;
      }
      /** A synthetic pointer event on the slider; no real touch or mouse input is involved. */
      const press = (
        type: "pointerdown" | "pointerup" | "pointercancel",
        init: PointerEventInit = {},
      ) =>
        fireEvent(
          slider(),
          new PointerEvent(type, {
            bubbles: true,
            pointerId: 1,
            pointerType: "touch",
            isPrimary: true,
            ...init,
          }),
        );

      it("phone_scrubber_renders_in_rail_at_compact_width", async () => {
        await onPhoneMonths(390);

        expect(
          screen.getAllByRole("slider", { name: "Jump to month" }),
        ).toHaveLength(1);
        expect(slider().closest(".rail")).not.toBeNull();
        expect(slider().closest("header")).toBeNull();
        await widen(720);
        expect(slider().closest(".rail")).not.toBeNull();
      });

      it("desktop_scrubber_stays_in_header", async () => {
        await onPhoneMonths(721);

        expect(slider().closest("header")).not.toBeNull();
        expect(document.querySelector(".rail")).toBeNull();
        await widen(1280);
        expect(slider().closest("header")).not.toBeNull();
        expect(document.querySelector(".rail")).toBeNull();
      });

      it("scrubber_valuetext_is_month", async () => {
        await onPhoneMonths(390);
        const heading = (key: string) =>
          document.querySelector(`[data-month-key="${key}"] h2`)?.textContent;

        expect(slider().getAttribute("aria-valuetext")).toBe(heading(keyOf(0)));
        await fireEvent.input(slider(), { target: { value: "3" } });
        await waitFor(() => {
          expect(slider().getAttribute("aria-valuetext")).toBe(
            heading(keyOf(3)),
          );
        });
        await widen(1280);
        expect(slider().getAttribute("aria-valuetext")).toBe(heading(keyOf(3)));
      });

      it("phone_scrubber_drag_loads_only_target_and_neighbours", async () => {
        const app = await onPhoneMonths(390);
        const before = monthRequests(app).length;

        // A synthetic drag across 17 months with the pointer down: the grid scrolls, nothing is read.
        await press("pointerdown");
        for (const value of [2, 5, 8, 11, 14, 17]) {
          await fireEvent.input(slider(), { target: { value: String(value) } });
        }
        await tick();
        expect(monthRequests(app).length).toBe(before);

        await press("pointerup");
        await waitFor(() => {
          expect(monthRequests(app)).toEqual(
            expect.arrayContaining([keyOf(16), keyOf(17), keyOf(18)]),
          );
        });
        const after = monthRequests(app).slice(before);
        expect([...new Set(after)].sort()).toEqual(
          [keyOf(16), keyOf(17), keyOf(18)].sort(),
        );
      });

      it("phone_scrubber_keyboard_matches_desktop", async () => {
        const run = async () => {
          const seen: string[] = [];
          for (const key of [
            "End",
            "PageUp",
            "PageUp",
            "Home",
            "PageDown",
            "PageDown",
          ]) {
            await fireEvent.keyDown(slider(), { key });
            seen.push(slider().value);
          }
          return seen;
        };
        await onPhoneMonths(390);
        const phone = await run();
        await widen(1280);
        await fireEvent.keyDown(slider(), { key: "Home" });
        const desktop = await run();

        expect(phone).toEqual(["19", "18", "17", "0", "1", "2"]);
        expect(desktop).toEqual(phone);
      });

      it("phone_scrubber_up_and_down_follow_the_vertical_rail", async () => {
        await onPhoneMonths(390);
        await fireEvent.input(slider(), { target: { value: "5" } });

        // Newest at the top: Up goes towards it, Down away from it.
        await fireEvent.keyDown(slider(), { key: "ArrowDown" });
        expect(slider().value).toBe("6");
        await fireEvent.keyDown(slider(), { key: "ArrowUp" });
        await fireEvent.keyDown(slider(), { key: "ArrowUp" });
        expect(slider().value).toBe("4");
      });

      it("scrubber_jump_keeps_its_month_when_the_scroll_event_follows", async () => {
        await onPhoneMonths(390);
        let top = 0;
        Object.defineProperty(grid(), "scrollTop", {
          configurable: true,
          get: () => top,
          set: (value: number) => {
            top = value;
          },
        });

        await fireEvent.input(slider(), { target: { value: "3" } });
        // The month is shorter than half the grid, so the middle of the grid is already the next one.
        await fireEvent.scroll(grid());

        expect(slider().value).toBe("3");
        // A scroll somewhere else is the member's own, and the month follows it.
        top += 700;
        await fireEvent.scroll(grid());
        await waitFor(() => {
          expect(Number(slider().value)).toBeGreaterThan(3);
        });
      });

      it("phone_scrubber_bubble_names_the_month_while_dragging", async () => {
        await onPhoneMonths(390);
        const bubble = () => present(document.querySelector(".rail .bubble"));
        expect(bubble().getAttribute("aria-hidden")).toBe("true");
        expect(bubble().classList.contains("shown")).toBe(false);

        await press("pointerdown");
        await fireEvent.input(slider(), { target: { value: "3" } });
        expect(bubble().classList.contains("shown")).toBe(true);
        expect(bubble().textContent).toBe(
          slider().getAttribute("aria-valuetext"),
        );

        // It stays for about a second after the release, then goes.
        await press("pointerup");
        expect(bubble().classList.contains("shown")).toBe(true);
        await waitFor(
          () => {
            expect(bubble().classList.contains("shown")).toBe(false);
          },
          { timeout: 2500 },
        );
      });

      /** The grid scrolls as the member's own scroll, whatever the scrubber did. */
      function scrollable() {
        let top = 0;
        Object.defineProperty(grid(), "scrollTop", {
          configurable: true,
          get: () => top,
          set: (value: number) => {
            top = value;
          },
        });
        return async (to: number) => {
          top = to;
          await fireEvent.scroll(grid());
        };
      }
      /**
       * A drag of the thumb to month 10 that `interrupt` ends without a release on the thumb. Nothing is
       * read while it lasts; then the three months around 10 are read once each, and the grid scrolls on
       * its own again.
       */
      async function interrupted(interrupt: () => Promise<unknown>) {
        const app = await onPhoneMonths(390);
        const scrollTo = scrollable();
        const before = monthRequests(app).length;
        await press("pointerdown");
        await fireEvent.input(slider(), { target: { value: "10" } });
        await tick();
        expect(monthRequests(app).length).toBe(before);

        await interrupt();

        await waitFor(() => {
          expect(monthRequests(app).slice(before).sort()).toEqual(
            [keyOf(9), keyOf(10), keyOf(11)].sort(),
          );
        });
        await scrollTo(700);
        await waitFor(() => {
          expect(Number(slider().value)).toBeLessThan(10);
        });
        return { app, before };
      }

      it("secondary_button_press_does_not_start_scrub", async () => {
        const app = await onPhoneMonths(390);
        const scrollTo = scrollable();
        const before = monthRequests(app).length;

        // A context menu opens on the press and no release ever reaches the thumb.
        await press("pointerdown", {
          pointerType: "mouse",
          button: 2,
          buttons: 2,
        });
        // The grid is not held by a drag that never began: scrolling picks its month and reads it.
        await scrollTo(1900);

        await waitFor(() => {
          expect(monthRequests(app).length).toBeGreaterThan(before);
        });
        expect(Number(slider().value)).toBeGreaterThan(5);
      });

      it("ctrl_click_does_not_start_scrub", async () => {
        const app = await onPhoneMonths(390);
        const scrollTo = scrollable();
        const before = monthRequests(app).length;

        await press("pointerdown", {
          pointerType: "mouse",
          button: 0,
          ctrlKey: true,
        });
        await scrollTo(1900);

        await waitFor(() => {
          expect(monthRequests(app).length).toBeGreaterThan(before);
        });
        expect(Number(slider().value)).toBeGreaterThan(5);
      });

      it("second_touch_does_not_start_scrub", async () => {
        const app = await onPhoneMonths(390);
        const scrollTo = scrollable();
        const before = monthRequests(app).length;

        await press("pointerdown", { pointerId: 2, isPrimary: false });
        await scrollTo(1900);

        await waitFor(() => {
          expect(monthRequests(app).length).toBeGreaterThan(before);
        });
      });

      it("context_menu_during_scrub_ends_it", async () => {
        await interrupted(() => fireEvent.contextMenu(slider()));
      });

      it("release_outside_scrubber_ends_scrub_and_loads_once", async () => {
        await interrupted(() =>
          fireEvent(
            document.body,
            new PointerEvent("pointerup", {
              bubbles: true,
              pointerId: 1,
              pointerType: "touch",
              isPrimary: true,
            }),
          ),
        );
      });

      it("cancel_outside_scrubber_ends_scrub", async () => {
        await interrupted(() =>
          fireEvent(
            document.body,
            new PointerEvent("pointercancel", {
              bubbles: true,
              pointerId: 1,
              pointerType: "touch",
              isPrimary: true,
            }),
          ),
        );
      });

      it("lost_capture_ends_scrub", async () => {
        await interrupted(() =>
          fireEvent(
            slider(),
            new PointerEvent("lostpointercapture", {
              bubbles: true,
              pointerId: 1,
              pointerType: "touch",
              isPrimary: true,
            }),
          ),
        );
      });

      it("input_blur_ends_scrub", async () => {
        await interrupted(() => fireEvent.blur(slider()));
      });

      it("window_blur_ends_scrub", async () => {
        await interrupted(() => fireEvent.blur(window));
      });

      it("change_ends_scrub", async () => {
        await interrupted(() => fireEvent.change(slider()));
      });

      it("release_and_change_load_once", async () => {
        const app = await onPhoneMonths(390);
        const before = monthRequests(app).length;

        await press("pointerdown");
        await fireEvent.input(slider(), { target: { value: "10" } });
        await press("pointerup");
        await fireEvent.change(slider());
        await tick();

        await waitFor(() => {
          expect(monthRequests(app).slice(before).sort()).toEqual(
            [keyOf(9), keyOf(10), keyOf(11)].sort(),
          );
        });
      });

      it("breakpoint_remount_during_scrub_ends_it", async () => {
        const app = await onPhoneMonths(390);
        const scrollTo = scrollable();
        const before = monthRequests(app).length;
        await press("pointerdown");
        await fireEvent.input(slider(), { target: { value: "10" } });
        await tick();
        expect(monthRequests(app).length).toBe(before);
        const bubble = () => present(document.querySelector(".rail .bubble"));
        expect(bubble().classList.contains("shown")).toBe(true);

        // The layout leaves the rail mid-drag, and the thumb is a new element that never sees a release.
        vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
        try {
          await widen(1280);
          await vi.advanceTimersByTimeAsync(50);
          expect(monthRequests(app).slice(before).sort()).toEqual(
            [keyOf(9), keyOf(10), keyOf(11)].sort(),
          );
          await widen(390);
          await vi.advanceTimersByTimeAsync(50);
          expect(bubble().classList.contains("shown")).toBe(true);
          await vi.advanceTimersByTimeAsync(1600);
          expect(bubble().classList.contains("shown")).toBe(false);
        } finally {
          vi.useRealTimers();
        }
        await scrollTo(700);
        await waitFor(() => {
          expect(Number(slider().value)).toBeLessThan(10);
        });
      });

      /** A pointer of another kind or id, as the page sees it: events on the body bubble up to the window. */
      const elsewhere = (
        type:
          "pointerdown" | "pointerup" | "pointercancel" | "lostpointercapture",
        id: number,
        kind = "touch",
      ) =>
        fireEvent(
          type === "lostpointercapture" ? slider() : document.body,
          new PointerEvent(type, {
            bubbles: true,
            pointerId: id,
            pointerType: kind,
            isPrimary: false,
          }),
        );
      /**
       * A drag with pointer `id` of `kind` that another pointer touches in the middle. Nothing is read until
       * the release, then the three months around the last one are read once each.
       */
      async function dragWithBystander(
        width: number,
        kind: string,
        id: number,
        bystander: () => Promise<unknown>,
      ) {
        const app = await onPhoneMonths(width);
        const before = monthRequests(app).length;
        await press("pointerdown", { pointerId: id, pointerType: kind });
        for (const value of [4, 7])
          await fireEvent.input(slider(), { target: { value: String(value) } });
        await bystander();
        for (const value of [10, 13])
          await fireEvent.input(slider(), { target: { value: String(value) } });
        await tick();
        expect(monthRequests(app).length).toBe(before);

        await press("pointerup", { pointerId: id, pointerType: kind });
        await waitFor(() => {
          expect(monthRequests(app).slice(before).sort()).toEqual(
            [keyOf(12), keyOf(13), keyOf(14)].sort(),
          );
        });
      }

      it("second_touch_release_keeps_drag_and_loads_once", async () => {
        await dragWithBystander(390, "touch", 1, async () => {
          await elsewhere("pointerdown", 2);
          await elsewhere("pointerup", 2);
        });
      });

      it("second_touch_cancel_keeps_drag", async () => {
        await dragWithBystander(390, "touch", 1, async () => {
          await elsewhere("pointerdown", 2);
          await elsewhere("pointercancel", 2);
        });
      });

      it("unrelated_lost_capture_keeps_drag", async () => {
        await dragWithBystander(390, "touch", 1, () =>
          elsewhere("lostpointercapture", 3),
        );
      });

      it("desktop_drag_ignores_unrelated_pointer_release", async () => {
        await dragWithBystander(1280, "mouse", 1, async () => {
          await elsewhere("pointerup", 7, "pen");
          await elsewhere("pointerup", 8, "touch");
        });
      });

      it("desktop_drag_interrupted_by_window_blur_settles_once", async () => {
        const app = await onPhoneMonths(1280);
        const before = monthRequests(app).length;
        await press("pointerdown", { pointerType: "mouse" });
        for (const value of [4, 10])
          await fireEvent.input(slider(), { target: { value: String(value) } });
        expect(monthRequests(app).length).toBe(before);

        await fireEvent.blur(window);
        await waitFor(() => {
          expect(monthRequests(app).slice(before).sort()).toEqual(
            [keyOf(9), keyOf(10), keyOf(11)].sort(),
          );
        });
        const settled = monthRequests(app).length;
        // The release that comes later finds nothing to settle.
        await press("pointerup", { pointerType: "mouse" });
        await tick();
        expect(monthRequests(app).length).toBe(settled);
      });

      it("scrubber_keeps_focus_across_the_breakpoint", async () => {
        await onPhoneMonths(390);
        slider().focus();

        await widen(1280);

        await waitFor(() => {
          expect(document.activeElement).toBe(slider());
        });
        expect(slider().closest("header")).not.toBeNull();
      });
    });

    it("phone_width_virtualises_rows", async () => {
      await onPhone(240);

      const rendered = document.querySelectorAll('[role="option"]').length;

      // Three columns of the rows in view plus the buffer, not the 240 tiles of the month.
      expect(rendered).toBeGreaterThan(0);
      expect(rendered % 3).toBe(0);
      expect(rendered).toBeLessThanOrEqual(30);
      const first = tile(1);
      expect(first?.style.width).toMatch(/^32\./);
      expect(first?.style.height).toMatch(/^127\./);
    });

    it("resize_keeps_active_tile_visible", async () => {
      await onPhone(240, 960);
      const timeline = grid();
      let top = 0;
      Object.defineProperty(timeline, "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });
      timeline.focus();
      await fireEvent.keyDown(timeline, { key: "ArrowRight" });
      for (let step = 0; step < 20; step += 1)
        await fireEvent.keyDown(timeline, { key: "ArrowDown" });
      await fireEvent.scroll(timeline);
      await waitFor(() => {
        expect(document.getElementById(active() ?? "")).not.toBeNull();
      });
      const before = active();

      await widen(390);

      // The active tile is still rendered and inside the viewport after the columns changed.
      await waitFor(() => {
        const node = document.getElementById(active() ?? "");
        expect(node).not.toBeNull();
        const tileTop = Number.parseFloat(node?.style.top ?? "NaN");
        const canvasTop = 64;
        expect(tileTop + canvasTop).toBeGreaterThanOrEqual(top - 1);
        expect(tileTop + canvasTop).toBeLessThan(top + 600);
      });
      expect(active()).toBe(before);
    });

    /** The container is this wide and this tall from now on; one resize event tells the grid. */
    const resize = async (width: number, height: number) => {
      Object.defineProperty(HTMLElement.prototype, "clientHeight", {
        configurable: true,
        get: () => height,
      });
      await widen(width);
    };
    /** Opens at 390 px with the first tile active and its row at the bottom edge of a 600 px viewport. */
    async function activeAtBottom() {
      await onPhone(240, 390);
      const timeline = grid();
      const scroll = scrollable(timeline);
      timeline.focus();
      await fireEvent.keyDown(timeline, { key: "ArrowRight" });
      for (let step = 0; step < 12; step += 1)
        await fireEvent.keyDown(timeline, { key: "ArrowDown" });
      await fireEvent.scroll(timeline);
      await waitFor(() => {
        expect(document.getElementById(active() ?? "")).not.toBeNull();
      });
      return { timeline, scroll };
    }
    /** Whether the active tile's row lies inside a viewport of this height at this scroll position. */
    const rowInView = (top: number, height: number) => {
      const node = document.getElementById(active() ?? "");
      if (!node) return false;
      const row = 32 + Number.parseFloat(node.style.top);
      return (
        row >= top - 1 &&
        row + Number.parseFloat(node.style.height) <= top + height + 1
      );
    };

    it("height_shrink_keeps_visible_active_tile_in_view", async () => {
      const { scroll } = await activeAtBottom();
      expect(rowInView(scroll.top, 600)).toBe(true);

      await resize(390, 300);

      // Only the height changed: the columns and the row height did not, yet the tile has to stay in view.
      await waitFor(() => {
        expect(rowInView(scroll.top, 300)).toBe(true);
      });
    });

    it("height_shrink_with_offscreen_active_keeps_scroll", async () => {
      const { timeline, scroll } = await activeAtBottom();
      scroll.top = 20_000;
      await fireEvent.scroll(timeline);
      const where = scroll.top;
      expect(rowInView(where, 600)).toBe(false);

      await resize(390, 300);
      await tick();
      await tick();

      // A height change alone does not move the grid, and the active tile stays where it was.
      expect(scroll.top).toBe(where);
      expect(rowInView(where, 300)).toBe(false);
    });

    it("width_and_height_change_uses_previous_height_for_visibility", async () => {
      const { scroll } = await activeAtBottom();
      expect(rowInView(scroll.top, 600)).toBe(true);

      await resize(720, 300);

      // The tile was in view at 600 px, so it is kept in view at 300 px, whatever the new columns are.
      await waitFor(() => {
        expect(rowInView(scroll.top, 300)).toBe(true);
      });
    });
  });

  describe("Media type filter", () => {
    const radio = (name: string) => screen.getByRole("radio", { name });
    const checked = (name: string) => (radio(name) as HTMLInputElement).checked;
    const lastNavigation = (app: ReturnType<typeof open>) =>
      app.ctx.calls.navigate.at(-1);
    const library = () => [
      asset(1),
      asset(2, { kind: "video" }),
      asset(3),
      asset(4, { kind: "video", favourite: true }),
      asset(5, { favourite: true }),
    ];
    const shown = () =>
      [...document.querySelectorAll('[role="option"]')].map(
        (option) => option.id,
      );
    const ids = (...ns: number[]) => ns.map((n) => `asset-${assetId(n)}`);
    const reads = (app: ReturnType<typeof open>) =>
      app.ctx.calls.api.filter((call) =>
        call.startsWith("GET /api/photos/v1/timeline/buckets"),
      );

    it("kind_filter_sets_route", async () => {
      const app = open(library());
      await tiles();
      expect(
        screen.getByRole("radiogroup", { name: "Media type" }),
      ).not.toBeNull();
      expect(checked("All")).toBe(true);

      await fireEvent.click(radio("Videos"));

      expect(lastNavigation(app)).toEqual({
        path: "/?kind=video",
        replace: false,
      });
      await waitFor(() => {
        expect(checked("Videos")).toBe(true);
      });
      await fireEvent.click(radio("Photos"));
      expect(lastNavigation(app)).toEqual({
        path: "/?kind=photo",
        replace: false,
      });
    });

    it("kind_all_removes_param", async () => {
      const app = open(
        library(),
        gone,
        { kind: "user" },
        "/?view=favourites&kind=video",
      );
      await tiles();
      expect(checked("Videos")).toBe(true);

      await fireEvent.click(radio("All"));

      expect(lastNavigation(app)).toEqual({
        path: "/?view=favourites",
        replace: false,
      });
      await waitFor(() => {
        expect(checked("All")).toBe(true);
      });
    });

    it("kind_filter_requests_with_kind", async () => {
      const app = open(library());
      await tiles();

      await fireEvent.click(radio("Videos"));

      await waitFor(() => {
        expect(shown()).toEqual(ids(2, 4));
      });
      expect(reads(app)).toContain(
        "GET /api/photos/v1/timeline/buckets?view=timeline&kind=video",
      );
      expect(reads(app)).toContain(
        "GET /api/photos/v1/timeline/buckets/2026-07?view=timeline&kind=video",
      );
    });

    it("kind_and_view_combine", async () => {
      const app = open(library(), gone, { kind: "user" }, "/?kind=video");
      await tiles();
      expect(shown()).toEqual(ids(2, 4));

      await fireEvent.click(place("Favourites"));

      expect(lastNavigation(app)).toEqual({
        path: "/?kind=video&view=favourites",
        replace: false,
      });
      await waitFor(() => {
        expect(shown()).toEqual(ids(4));
      });
      expect(checked("Videos")).toBe(true);
      await fireEvent.click(radio("Photos"));
      await waitFor(() => {
        expect(shown()).toEqual(ids(5));
      });
      expect(chosen("Favourites")).toBe("page");
    });

    it("kind_change_clears_selection_and_scroll", async () => {
      const months = Array.from(
        { length: 24 },
        (_, n) =>
          `${String(2026 - Math.floor(n / 12))}-${String(12 - (n % 12)).padStart(2, "0")}`,
      );
      open(
        months.map((key, n) =>
          asset(n + 1, {
            taken_local: `${key}-12T10:00:01`,
            kind: n === 0 ? "video" : "photo",
          }),
        ),
      );
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(
        present(document.getElementById(`asset-${assetId(1)}`)),
      );
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("1 selected");
      });
      const timeline = screen.getByRole("listbox", { name: "Photo timeline" });
      let top = 0;
      Object.defineProperty(timeline, "scrollTop", {
        configurable: true,
        get: () => top,
        set: (value: number) => {
          top = value;
        },
      });
      top = 5000;
      await fireEvent.scroll(timeline);
      const record = recordStatus(pageStatus());

      await fireEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );
      await fireEvent.click(radio("Videos"));

      await waitFor(() => {
        expect(document.querySelectorAll('[role="option"]')).toHaveLength(1);
      });
      // Select mode is left, "0 selected" is said once, and the new list starts from the top.
      expect(
        screen
          .getByRole("button", { name: "Select" })
          .getAttribute("aria-pressed"),
      ).toBe("false");
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("0 selected");
      });
      await tick();
      expect(
        record.stop().filter((text) => text === "0 selected"),
      ).toHaveLength(1);
      const fresh = screen.getByRole("listbox", { name: "Photo timeline" });
      expect(fresh).not.toBe(timeline);
      expect(
        document.getElementById(
          fresh.getAttribute("aria-activedescendant") ?? "",
        ),
      ).not.toBeNull();
      expect(
        document.querySelector(
          `[data-month-key="${months[0] ?? ""}"] [role="option"]`,
        ),
      ).not.toBeNull();
    });

    it("kind_change_outside_select_mode_says_nothing", async () => {
      open(library());
      await tiles();
      const record = recordStatus(pageStatus());

      await fireEvent.click(radio("Videos"));
      await waitFor(() => {
        expect(shown()).toEqual(ids(2, 4));
      });

      expect(record.stop().filter((text) => text.endsWith("selected"))).toEqual(
        [],
      );
    });

    it("kind_change_closes_the_viewer", async () => {
      open(library());
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      await screen.findByRole("dialog");

      await fireEvent.click(radio("Videos"));

      await waitFor(() => {
        expect(screen.queryByRole("dialog")).toBeNull();
      });
    });

    it("kind_change_ignores_stale_responses", async () => {
      const app = open(library());
      await tiles();
      // A list read of every kind is running when the member filters.
      const release = app.holdList();
      app.emit();
      await waitFor(() => {
        expect(
          reads(app).filter((call) => call.includes("buckets?")).length,
        ).toBeGreaterThan(1);
      });

      await fireEvent.click(radio("Videos"));
      await waitFor(() => {
        expect(shown()).toEqual(ids(2, 4));
      });
      release(
        json(
          { buckets: [{ key: "2026-07", count: 5, etag: '"late"' }] },
          '"late-list"',
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 30));

      expect(shown()).toEqual(ids(2, 4));
    });

    it("kind_change_during_bulk_write_drops_its_settlement", async () => {
      const app = open([
        asset(1),
        asset(2),
        asset(3),
        asset(4, { kind: "video" }),
        asset(5, { kind: "video" }),
      ]);
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(
        present(document.getElementById(`asset-${assetId(2)}`)),
      );
      await fireEvent.click(
        present(document.getElementById(`asset-${assetId(3)}`)),
      );
      const answers: ((response: Response) => void)[] = [];
      app.answerState(
        () =>
          new Promise<Response>((resolve) => {
            answers.push(resolve);
          }),
      );
      await fireEvent.click(present(action("Archive") ?? undefined));
      await waitFor(() => {
        expect(app.writes).toHaveLength(1);
      });
      await fireEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );
      radio("Videos").focus();
      await fireEvent.click(radio("Videos"));
      await waitFor(() => {
        expect(shown()).toEqual(ids(4, 5));
      });

      present(answers[0])(
        json(
          {
            results: [asset(2).id, asset(3).id].map((id) => ({
              id,
              status: "updated",
            })),
          },
          '"s"',
        ),
      );
      await new Promise((resolve) => setTimeout(resolve, 50));

      // The write belongs to the filter left behind: nothing of it is said or moved.
      expect(shown()).toEqual(ids(4, 5));
      expect(document.activeElement).toBe(radio("Videos"));
      expect(pageStatus().textContent).not.toBe("Archived 2 photos");
    });

    it("kind_change_during_held_refresh_drops_old_tiles", async () => {
      const app = open(library());
      await tiles();
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(
          document
            .querySelector('[data-month-key="2026-07"]')
            ?.getAttribute("aria-busy"),
        ).toBe("true");
      });

      await fireEvent.click(radio("Videos"));
      await waitFor(() => {
        expect(shown()).toEqual(ids(2, 4));
      });
      release(json({ items: library() }, '"late"'));
      await new Promise((resolve) => setTimeout(resolve, 50));

      expect(shown()).toEqual(ids(2, 4));
    });

    describe("a kind the filter does not know", () => {
      const route = "/?kind=foo&view=favourites";
      const requests = (app: ReturnType<typeof open>) =>
        app.ctx.calls.api.filter((call) =>
          call.startsWith("GET /api/photos/v1/timeline/buckets"),
        );

      it("unknown_kind_requests_buckets_without_kind", async () => {
        const app = open(library(), gone, { kind: "user" }, route);
        await tiles();

        const lists = requests(app).filter((call) => call.includes("buckets?"));
        expect(lists.length).toBeGreaterThan(0);
        for (const call of lists)
          expect(call).toBe(
            "GET /api/photos/v1/timeline/buckets?view=favourites",
          );
      });

      it("unknown_kind_requests_months_without_kind", async () => {
        const app = open(library(), gone, { kind: "user" }, route);
        await tiles();

        const months = requests(app).filter((call) =>
          call.includes("buckets/2026-07"),
        );
        expect(months.length).toBeGreaterThan(0);
        for (const call of months)
          expect(call).toBe(
            "GET /api/photos/v1/timeline/buckets/2026-07?view=favourites",
          );
      });

      it("unknown_kind_shows_all_and_retry_recovers", async () => {
        const app = open(library(), gone, { kind: "user" }, route);
        app.failNext(503, "2026-07", "urn:stube:problem:internal");
        const retry = await screen.findByRole("button", { name: "Try again" });
        expect(checked("All")).toBe(true);

        await fireEvent.click(retry);

        await waitFor(() => {
          expect(shown()).toEqual(ids(4, 5));
        });
        expect(checked("All")).toBe(true);
        expect(requests(app).filter((call) => call.includes("kind="))).toEqual(
          [],
        );
        // The route is left as it was.
        expect(app.ctx.calls.navigate).toEqual([]);
      });
    });

    it("kind_empty_states", async () => {
      const cases: [string, string, string][] = [
        [
          "/?kind=video",
          "No videos yet",
          "Videos will appear here when they are ready.",
        ],
        [
          "/?kind=photo&view=archive",
          "No photos in the Archive",
          "Archived photos appear here.",
        ],
        [
          "/?kind=video&view=archive",
          "No videos in the Archive",
          "Archived videos appear here.",
        ],
        [
          "/?kind=photo&view=favourites",
          "No photos in Favourites",
          "Favourite a photo and it will appear here.",
        ],
        [
          "/?kind=video&view=favourites",
          "No videos in Favourites",
          "Favourite a video and it will appear here.",
        ],
        [
          "/?view=favourites",
          "No favourites yet",
          "Favourite a photo and it will appear here.",
        ],
        ["/?view=archive", "Nothing archived", "Archived photos appear here."],
      ];
      for (const [route, title, description] of cases) {
        // One plain photo exists, so each of these views and kinds is empty.
        open([asset(1)], gone, { kind: "user" }, route);
        await screen.findByText(title);
        expect(screen.getByText(description)).not.toBeNull();
        for (const cleanup of mounted.splice(0)) cleanup();
        document.body.replaceChildren();
      }
    });

    it("no_kind_filter_for_link_sessions", async () => {
      open(library(), gone, { kind: "link" });
      await tiles();

      expect(
        screen.queryByRole("radiogroup", { name: "Media type" }),
      ).toBeNull();
      expect(screen.queryByRole("radio", { name: "Videos" })).toBeNull();
    });
  });

  describe("a refresh keeps a loaded month's tiles visible", () => {
    const grid = () => screen.getByRole("listbox", { name: "Photo timeline" });
    const month = () =>
      present(
        document.querySelector<HTMLElement>('[data-month-key="2026-07"]'),
      );
    const options = () => document.querySelectorAll('[role="option"]');
    const tile = (n: number) => document.getElementById(`asset-${assetId(n)}`);
    const answer = (items: readonly Record<string, unknown>[]) =>
      json({ items }, `"r${String(items.length)}"`);
    /** Opens three photos and starts a refresh of July that the test answers. */
    async function refreshing(
      items: readonly Record<string, unknown>[] = three(),
    ) {
      const app = open(items);
      await tiles();
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBe("true");
      });
      return { app, release };
    }

    it("revalidate_keeps_tiles_visible", async () => {
      const { release } = await refreshing();

      expect(options()).toHaveLength(3);
      expect(
        screen.queryByRole("progressbar", { name: /Loading July/ }),
      ).toBeNull();

      release(answer(three()));
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBeNull();
      });
      expect(options()).toHaveLength(3);
    });

    it("active_tile_stays_during_refresh", async () => {
      const app = open(three());
      await tiles();
      grid().focus();
      await fireEvent.keyDown(grid(), { key: "ArrowRight" });
      await fireEvent.keyDown(grid(), { key: "ArrowRight" });
      const active = grid().getAttribute("aria-activedescendant");
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBe("true");
      });

      expect(active).toBe(`asset-${assetId(2)}`);
      expect(grid().getAttribute("aria-activedescendant")).toBe(active);
      expect(document.getElementById(active ?? "")).not.toBeNull();
      // The arrows keep working on the tiles that are shown.
      await fireEvent.keyDown(grid(), { key: "ArrowRight" });
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(3)}`,
      );
      release(answer(three()));
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBeNull();
      });
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(3)}`,
      );
    });

    it("refreshing_month_marks_busy", async () => {
      const { release } = await refreshing();
      expect(month().getAttribute("aria-busy")).toBe("true");
      expect(document.querySelectorAll('[aria-busy="true"]')).toHaveLength(1);

      release(answer(three()));

      await waitFor(() => {
        expect(document.querySelector('[aria-busy="true"]')).toBeNull();
      });
    });

    it("removed_tile_disappears_after_refresh", async () => {
      const { release } = await refreshing();
      expect(tile(2)).not.toBeNull();

      release(answer([asset(1), asset(3)]));

      await waitFor(() => {
        expect(tile(2)).toBeNull();
      });
      expect(options()).toHaveLength(2);
    });

    it("chained_refresh_keeps_tiles_and_lands_on_latest_data", async () => {
      const { app, release } = await refreshing();
      // Another change arrives while the first read is out, so a second read follows it.
      app.setItems([asset(1), asset(3), asset(4)]);
      app.emit();
      let fewest = Number.POSITIVE_INFINITY;
      const watch = setInterval(() => {
        fewest = Math.min(fewest, options().length);
      }, 1);
      try {
        await new Promise((resolve) => setTimeout(resolve, 20));

        release(answer([asset(1), asset(2), asset(3)]));
        await waitFor(() => {
          expect(tile(4)).not.toBeNull();
          expect(month().hasAttribute("aria-busy")).toBe(false);
        });
      } finally {
        clearInterval(watch);
      }

      expect(tile(2)).toBeNull();
      expect(options()).toHaveLength(3);
      expect(fewest).toBeGreaterThan(0);
    });

    describe("archive_during_held_refresh", () => {
      /** Selects these tiles, starts a refresh of July that is held, and archives them meanwhile. */
      async function archiveWhileRefreshing(pick: readonly number[]) {
        const app = open([asset(1), asset(2), asset(3), asset(4), asset(5)]);
        await tiles();
        await fireEvent.click(screen.getByRole("button", { name: "Select" }));
        for (const n of pick) await fireEvent.click(present(tile(n)));
        const release = app.hold();
        app.emit();
        await waitFor(() => {
          expect(month().getAttribute("aria-busy")).toBe("true");
        });
        expect(options()).toHaveLength(5);

        await fireEvent.click(present(action("Archive") ?? undefined));
        await waitFor(() => {
          expect(app.writes).toHaveLength(1);
        });
        const remaining = [asset(1), asset(4), asset(5)].filter(
          (item) => !pick.some((n) => asset(n).id === item.id),
        );
        release(answer(remaining));
        await waitFor(() => {
          expect(tile(pick[0] ?? 0)).toBeNull();
        });
        return app;
      }
      const active = () => grid().getAttribute("aria-activedescendant");

      it("archive_during_held_refresh_moves_to_next_neighbour", async () => {
        await archiveWhileRefreshing([2, 3]);

        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(4)}`);
        });
        await waitFor(() => {
          expect(document.activeElement).toBe(grid());
        });
      });

      it("archive_during_held_refresh_falls_back_to_previous_neighbour", async () => {
        await archiveWhileRefreshing([4, 5]);

        await waitFor(() => {
          expect(active()).toBe(`asset-${assetId(3)}`);
        });
        await waitFor(() => {
          expect(document.activeElement).toBe(grid());
        });
      });
    });

    it("failed_month_retry_shows_spinner_not_hidden_items", async () => {
      const app = open(three());
      await tiles();
      app.failAlways(503, "2026-07", "urn:stube:problem:internal");
      app.replaceItems([...three(), asset(4)]);
      const retry = await screen.findByRole("button", { name: "Try again" });
      // Its items are kept for the viewer, not for the grid.
      expect(options()).toHaveLength(0);
      const release = app.hold();

      await fireEvent.click(retry);

      await waitFor(() => {
        expect(
          screen.getByRole("progressbar", { name: /Loading July/ }),
        ).not.toBeNull();
      });
      expect(options()).toHaveLength(0);
      expect(month().getAttribute("aria-busy")).toBeNull();
      release(answer(three()));
      await waitFor(() => {
        expect(options()).toHaveLength(3);
      });
    });

    it("transient_failure_to_read_a_newer_month_keeps_viewer_and_hides_tiles", async () => {
      const app = open(three());
      const { options: shown } = await tiles();
      await fireEvent.click(present(shown[1]));
      const dialog = await screen.findByRole("dialog");
      app.failNext(503);
      app.replaceItems([...three(), asset(4)]);

      await waitFor(() => {
        expect(month().textContent).toContain("Gone");
      });

      expect(screen.queryByRole("dialog")).toBe(dialog);
      expect(dialog.textContent).toContain("2 of 3 loaded");
      expect(options()).toHaveLength(0);
    });

    it("forbidden_refresh_drops_tiles", async () => {
      const { release } = await refreshing();
      expect(options()).toHaveLength(3);

      release(
        new Response(
          JSON.stringify({ type: "about:blank", title: "Gone", status: 403 }),
          {
            status: 403,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      );

      await waitFor(() => {
        expect(options()).toHaveLength(0);
      });
      expect(month().getAttribute("aria-busy")).toBeNull();
    });

    it("selection_survives_refresh_with_visible_tiles", async () => {
      const app = open(three());
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(present(tile(1)));
      await fireEvent.click(present(tile(2)));
      await waitFor(() => {
        expect(pageStatus().textContent).toBe("2 selected");
      });
      const release = app.hold();
      app.emit();
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBe("true");
      });

      // The tiles are there and stay chosen while the month is read, and after it.
      expect(tile(1)?.getAttribute("aria-selected")).toBe("true");
      expect(tile(2)?.getAttribute("aria-selected")).toBe("true");
      release(answer(three()));
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBeNull();
      });
      expect(pageStatus().textContent).toBe("2 selected");
      expect(tile(2)?.getAttribute("aria-selected")).toBe("true");
    });

    it("bulk_archive_focus_settles_after_visible_refresh", async () => {
      const app = open([1, 2, 3, 4, 5].map((n) => asset(n)));
      await tiles();
      await fireEvent.click(screen.getByRole("button", { name: "Select" }));
      await fireEvent.click(present(tile(2)));
      await fireEvent.click(present(tile(3)));
      const release = app.hold();
      await fireEvent.click(present(action("Archive") ?? undefined));
      await waitFor(() => {
        expect(app.ctx.calls.toast.at(-1)?.message).toBe("Archived 2 photos");
      });
      await waitFor(() => {
        expect(month().getAttribute("aria-busy")).toBe("true");
      });

      // While the month is read the tiles are still there; the active tile moves after it.
      expect(options()).toHaveLength(5);
      expect(grid().getAttribute("aria-activedescendant")).toBe(
        `asset-${assetId(3)}`,
      );
      release(answer([asset(1), asset(4), asset(5)]));

      await waitFor(() => {
        expect(grid().getAttribute("aria-activedescendant")).toBe(
          `asset-${assetId(4)}`,
        );
      });
      await waitFor(() => {
        expect(document.activeElement).toBe(grid());
      });
      expect(options()).toHaveLength(3);
    });
  });

  it("grid_navigation_skips_error_month_items", async () => {
    const months = ["2026-07", "2026-06", "2026-05"];
    const app = open([
      asset(1, { taken_local: "2026-07-12T10:00:01" }),
      asset(2, { taken_local: "2026-06-12T10:00:01" }),
      asset(3, { taken_local: "2026-06-12T10:00:02" }),
      asset(4, { taken_local: "2026-05-12T10:00:01" }),
    ]);
    await tiles();
    await fireEvent.input(
      screen.getByRole("slider", { name: "Jump to month" }),
      {
        target: { value: "1" },
      },
    );
    await waitFor(() => {
      for (const key of months)
        expect(
          document
            .querySelector(`[data-month-key="${key}"]`)
            ?.getAttribute("data-loaded"),
        ).toBe("true");
    });
    const listbox = screen.getByRole("listbox", { name: "Photo timeline" });
    await fireEvent.click(
      present(document.getElementById(`asset-${assetId(1)}`)),
    );
    await screen.findByRole("dialog");
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    // June now fails to load again but keeps the two assets it had.
    app.failAlways(403, "2026-06");
    app.emit();
    await waitFor(() => {
      expect(
        document.querySelector('[data-month-key="2026-06"]')?.textContent,
      ).toContain("Gone");
    });
    const hidden = [`asset-${assetId(2)}`, `asset-${assetId(3)}`];

    for (const [key, expected] of [
      ["ArrowRight", 4],
      ["ArrowLeft", 1],
      ["ArrowDown", 4],
      ["ArrowUp", 1],
    ] as const) {
      await fireEvent.keyDown(listbox, { key });
      expect([key, listbox.getAttribute("aria-activedescendant")]).toEqual([
        key,
        `asset-${assetId(expected)}`,
      ]);
      expect(hidden).not.toContain(
        listbox.getAttribute("aria-activedescendant"),
      );
    }
    await fireEvent.keyDown(listbox, { key: "ArrowRight" });
    await fireEvent.keyDown(listbox, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    expect(dialog.querySelector("img.preview")?.getAttribute("src")).toContain(
      assetId(4),
    );
  });

  describe("info panel", () => {
    const uuid = (n: number) => assetId(n);
    const detail = (n: number, extra: Record<string, unknown> = {}) => ({
      id: `stube:photos:asset:${assetId(n)}`,
      kind: "photo",
      file_name: `IMG_${String(n)}.jpg`,
      taken_local: `2026-07-12 10:00:0${String(n)}.0`,
      tz_offset_min: 120,
      sources: { taken: "exif" },
      camera: {
        make: "Pixel",
        model: "8",
        lens: null,
        f_number: 1.8,
        exposure_s: 0.005,
        iso: 100,
        focal_mm: 6.9,
      },
      description: null,
      width: 4000,
      height: 3000,
      duration_ms: null,
      ...extra,
    });
    const full = (n: number) =>
      detail(n, {
        location: { latitude: 48.1, longitude: 11.5, altitude: null },
        place: { city: "Munich", region: "Bavaria", country: "Germany" },
        file_path: `Photos/IMG_${String(n)}.jpg`,
      });
    const byId =
      (answers: Record<string, () => Response | Promise<Response>>) =>
      (id: string) =>
        (answers[id] ?? gone)();
    const ok = (body: unknown) => () => json(body, '"d"');

    async function openInfo(n = 1) {
      const { options } = await tiles();
      await fireEvent.click(present(options[n - 1]));
      const dialog = await screen.findByRole("dialog");
      await fireEvent.click(screen.getByRole("button", { name: "Info" }));
      return {
        dialog,
        panel: await screen.findByRole("complementary", { name: "Details" }),
      };
    }

    it("info_shows_only_authorized_fields", async () => {
      open(three(), byId({ [uuid(1)]: ok(detail(1)), [uuid(2)]: ok(full(2)) }));
      const { dialog, panel } = await openInfo();

      await waitFor(() => {
        expect(panel.textContent).toContain("IMG_1.jpg");
      });
      expect(panel.textContent).toContain("UTC+02:00");
      expect(panel.textContent).toContain("Pixel 8");
      expect(panel.textContent).toContain("4000 × 3000");
      for (const label of ["Place", "Coordinates", "Path"])
        expect(panel.textContent).not.toContain(label);
      expect(panel.textContent).not.toContain("Munich");

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });

      await waitFor(() => {
        expect(panel.textContent).toContain("Munich, Bavaria, Germany");
      });
      expect(panel.textContent).toContain("48.1");
      expect(panel.textContent).toContain("Photos/IMG_2.jpg");
    });

    it("info_follows_navigation_without_stale_metadata", async () => {
      let answer!: (response: Response) => void;
      const held = new Promise<Response>((resolve) => {
        answer = resolve;
      });
      open(three(), byId({ [uuid(1)]: ok(detail(1)), [uuid(2)]: () => held }));
      const { dialog, panel } = await openInfo();
      await waitFor(() => {
        expect(panel.textContent).toContain("IMG_1.jpg");
      });

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });

      expect(panel.textContent).not.toContain("IMG_1.jpg");
      expect(panel.getAttribute("aria-busy")).toBe("true");
      expect(within(panel).getByRole("progressbar")).not.toBeNull();
      answer(json(detail(2), '"d"'));
      await waitFor(() => {
        expect(panel.textContent).toContain("IMG_2.jpg");
      });
      expect(panel.getAttribute("aria-busy")).not.toBe("true");
    });

    it("late_response_for_previous_asset_is_ignored", async () => {
      let answer!: (response: Response) => void;
      const held = new Promise<Response>((resolve) => {
        answer = resolve;
      });
      open(three(), byId({ [uuid(1)]: () => held, [uuid(2)]: ok(detail(2)) }));
      const { dialog, panel } = await openInfo();

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });
      await waitFor(() => {
        expect(panel.textContent).toContain("IMG_2.jpg");
      });
      answer(json(detail(1), '"d"'));
      await new Promise((resolve) => setTimeout(resolve, 20));

      expect(panel.textContent).toContain("IMG_2.jpg");
      expect(panel.textContent).not.toContain("IMG_1.jpg");
    });

    it("info_access_loss_shows_unavailable", async () => {
      open(three(), byId({ [uuid(1)]: ok(detail(1)) }));
      const { dialog, panel } = await openInfo();
      await waitFor(() => {
        expect(panel.textContent).toContain("IMG_1.jpg");
      });

      await fireEvent.keyDown(dialog, { key: "ArrowRight" });

      await waitFor(() => {
        expect(panel.textContent).toContain("Details are no longer available");
      });
      expect(panel.textContent).not.toContain("IMG_1.jpg");
      expect(panel.querySelector("dl")).toBeNull();
    });

    /** Focuses the window while the timeline answers 304: the viewer keeps the same asset. */
    async function revalidateUnchanged(app: ReturnType<typeof open>) {
      const answer = app.hold();
      window.dispatchEvent(new Event("focus"));
      answer(new Response(null, { status: 304 }));
      await waitFor(() => {
        expect(monthLoaded()).toBe(true);
      });
    }

    it("info_refresh_drops_withdrawn_fields_for_same_asset", async () => {
      const answers: Record<string, () => Response | Promise<Response>> = {
        [uuid(1)]: ok(full(1)),
      };
      const app = open(three(), byId(answers));
      const { dialog, panel } = await openInfo();
      await waitFor(() => {
        expect(panel.textContent).toContain("Photos/IMG_1.jpg");
      });
      answers[uuid(1)] = ok(detail(1));

      await revalidateUnchanged(app);

      await waitFor(() => {
        expect(panel.textContent).not.toContain("Photos/IMG_1.jpg");
      });
      expect(screen.queryByRole("dialog")).toBe(dialog);
      expect(panel.textContent).toContain("IMG_1.jpg");
      for (const label of ["Place", "Coordinates", "Path"])
        expect(panel.textContent).not.toContain(label);
      expect(panel.textContent).not.toContain("Munich");
    });

    it("info_refresh_access_loss_shows_unavailable", async () => {
      const answers: Record<string, () => Response | Promise<Response>> = {
        [uuid(1)]: ok(full(1)),
      };
      const app = open(three(), byId(answers));
      const { dialog, panel } = await openInfo();
      await waitFor(() => {
        expect(panel.textContent).toContain("Photos/IMG_1.jpg");
      });
      answers[uuid(1)] = gone;

      await revalidateUnchanged(app);

      await waitFor(() => {
        expect(panel.textContent).toContain("Details are no longer available");
      });
      expect(screen.queryByRole("dialog")).toBe(dialog);
      expect(panel.textContent).not.toContain("IMG_1.jpg");
      expect(panel.textContent).not.toContain("Munich");
      expect(panel.querySelector("dl")).toBeNull();
    });

    it("info_toggle_is_keyboard_accessible", async () => {
      open(three(), byId({ [uuid(1)]: ok(detail(1)) }));
      const { options } = await tiles();
      await fireEvent.click(present(options[0]));
      await screen.findByRole("dialog");
      const toggle = screen.getByRole("button", { name: "Info" });
      const panel = present(
        document.getElementById(present(toggle.getAttribute("aria-controls"))),
      );

      expect(toggle.tagName).toBe("BUTTON");
      expect(toggle.hasAttribute("tabindex")).toBe(false);
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
      expect(panel.getAttribute("aria-label")).toBe("Details");
      expect(panel.hasAttribute("hidden")).toBe(true);
      await fireEvent.click(toggle);
      expect(toggle.getAttribute("aria-expanded")).toBe("true");
      expect(panel.hasAttribute("hidden")).toBe(false);
      expect(panel.getAttribute("tabindex")).toBe("0");
      await fireEvent.click(toggle);
      expect(toggle.getAttribute("aria-expanded")).toBe("false");
    });

    describe("Show in Files", () => {
      const fileOf = (n: number) => `stube:files:file:${assetId(n + 100)}`;
      const withSource = (n: number) =>
        detail(n, { source: { file: fileOf(n) } });
      const BUTTON = "Show in Files";
      const button = () => screen.queryByRole("button", { name: BUTTON });
      const FAILED = "Files couldn't open this file";

      function spyOpen(
        app: ReturnType<typeof open>,
        result: () => Promise<void> = () => Promise.resolve(),
      ) {
        const spy = vi.fn<(id: string) => Promise<void>>(() => result());
        app.ctx.objects.open = spy;
        return spy;
      }

      it("show_in_files_opens_file", async () => {
        const app = open(three(), byId({ [uuid(1)]: ok(withSource(1)) }));
        const spy = spyOpen(app);
        const { dialog } = await openInfo();

        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        await fireEvent.click(present(button()));

        expect(spy).toHaveBeenCalledTimes(1);
        expect(spy.mock.calls[0]).toEqual([fileOf(1)]);
        expect(screen.queryByRole("dialog")).toBe(dialog);
        expect(dialog.textContent).toContain("1 of 3 loaded");
        expect(dialog.querySelector("a, [download]")).toBeNull();
      });

      it("root_show_in_files_opens_object_without_mime", async () => {
        const app = open(three(), byId({ [uuid(1)]: ok(withSource(1)) }));
        const forwarded = app.ctx.objects.open.bind(app.ctx.objects);
        const spy = vi.fn((...args: Parameters<typeof forwarded>) =>
          forwarded(...args),
        );
        app.ctx.objects.open = spy;
        await openInfo();
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });

        await fireEvent.click(present(button()));

        // No second argument: the shell then uses the file's own type to pick the handler.
        expect(spy.mock.calls).toEqual([[fileOf(1)]]);
        expect(app.ctx.calls.objects).toEqual([fileOf(1)]);
      });

      it("show_in_files_absent_without_source", async () => {
        let late!: (response: Response) => void;
        const held = new Promise<Response>((resolve) => {
          late = resolve;
        });
        const answers: Record<string, () => Response | Promise<Response>> = {
          [uuid(1)]: ok(withSource(1)),
          [uuid(3)]: () => held,
        };
        const app = open(three(), byId(answers));
        const { dialog, panel } = await openInfo();
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        answers[uuid(1)] = ok(detail(1));

        const answer = app.hold();
        window.dispatchEvent(new Event("focus"));
        answer(new Response(null, { status: 304 }));
        await waitFor(() => {
          expect(button()).toBeNull();
        });
        expect(panel.textContent).toContain("IMG_1.jpg");

        await fireEvent.keyDown(dialog, { key: "ArrowRight" });
        await waitFor(() => {
          expect(panel.textContent).toContain(
            "Details are no longer available",
          );
        });
        expect(button()).toBeNull();

        await fireEvent.keyDown(dialog, { key: "ArrowRight" });
        expect(panel.getAttribute("aria-busy")).toBe("true");
        expect(button()).toBeNull();
        late(json(withSource(3), '"d"'));
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        expect(panel.textContent).not.toContain("couldn't");
      });

      it("show_in_files_follows_navigation", async () => {
        let late!: (response: Response) => void;
        const held = new Promise<Response>((resolve) => {
          late = resolve;
        });
        const app = open(
          three(),
          byId({ [uuid(1)]: () => held, [uuid(2)]: ok(withSource(2)) }),
        );
        const spy = spyOpen(app);
        const { dialog, panel } = await openInfo();

        await fireEvent.keyDown(dialog, { key: "ArrowRight" });
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        late(json(withSource(1), '"d"'));
        await new Promise((resolve) => setTimeout(resolve, 20));
        await fireEvent.click(present(button()));

        expect(panel.textContent).toContain("IMG_2.jpg");
        expect(spy).toHaveBeenCalledTimes(1);
        expect(spy.mock.calls[0]).toEqual([fileOf(2)]);
      });

      it("show_in_files_failure_keeps_focus_with_status", async () => {
        const app = open(
          three(),
          byId({ [uuid(1)]: ok(withSource(1)), [uuid(2)]: ok(withSource(2)) }),
        );
        spyOpen(app, () => Promise.reject(new Error("offline")));
        const { dialog, panel } = await openInfo();
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        present(button()).focus();

        await fireEvent.click(present(button()));

        await waitFor(() => {
          expect(within(panel).getByRole("status").textContent).toBe(FAILED);
        });
        expect(document.activeElement).toBe(button());
        expect(screen.queryByRole("dialog")).toBe(dialog);

        await fireEvent.keyDown(dialog, { key: "ArrowRight" });
        await waitFor(() => {
          expect(panel.textContent).toContain("IMG_2.jpg");
        });
        expect(within(panel).queryByRole("status")).toBeNull();
        expect(panel.textContent).not.toContain(FAILED);
      });

      /** Focuses "Show in Files", then makes the next read of the same asset `next`. */
      async function vanishWith(
        next: () => Response | Promise<Response>,
        { failing = false, unavailable = false } = {},
      ) {
        const answers: Record<string, () => Response | Promise<Response>> = {
          [uuid(1)]: ok(withSource(1)),
          [uuid(2)]: ok(withSource(2)),
        };
        const app = open(three(), byId(answers));
        spyOpen(
          app,
          failing ? () => Promise.reject(new Error("offline")) : undefined,
        );
        const { dialog, panel } = await openInfo();
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });
        present(button()).focus();
        if (failing) {
          await fireEvent.click(present(button()));
          await waitFor(() => {
            expect(within(panel).getByRole("status").textContent).toBe(FAILED);
          });
        }
        answers[uuid(1)] = next;

        await revalidateUnchanged(app);

        await waitFor(() => {
          expect(button()).toBeNull();
        });
        await waitFor(() => {
          expect(document.activeElement).toBe(dialog);
        });
        expect(document.activeElement).not.toBe(document.body);
        if (unavailable)
          expect(panel.textContent).toContain(
            "Details are no longer available",
          );
        await fireEvent.keyDown(dialog, { key: "ArrowRight" });
        expect(dialog.textContent).toContain("2 of 3 loaded");
        return { dialog, panel };
      }

      it("show_in_files_disappearing_on_refresh_returns_focus_to_dialog", async () => {
        await vanishWith(ok(detail(1)));
      });

      it("show_in_files_disappearing_on_404_returns_focus_to_dialog", async () => {
        await vanishWith(gone, { unavailable: true });
      });

      it("show_in_files_disappearing_with_failure_status_returns_focus_to_dialog", async () => {
        const { panel } = await vanishWith(ok(detail(1)), { failing: true });
        expect(within(panel).queryByRole("status")).toBeNull();
      });

      it("show_in_files_is_keyboard_operable", async () => {
        const app = open(three(), byId({ [uuid(1)]: ok(withSource(1)) }));
        const spy = spyOpen(app);
        await openInfo();
        await waitFor(() => {
          expect(button()).not.toBeNull();
        });

        const control = present(button());
        expect(control.tagName).toBe("BUTTON");
        expect(control.getAttribute("type")).toBe("button");
        expect(control.hasAttribute("tabindex")).toBe(false);
        expect(control.hasAttribute("disabled")).toBe(false);
        control.focus();
        expect(document.activeElement).toBe(control);
        // jsdom does not turn Enter and Space into clicks; the browser test presses them.
        await fireEvent.click(control);
        expect(spy).toHaveBeenCalledTimes(1);
      });
    });
  });
});
