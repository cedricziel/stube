/**
 * Previews in the list and grid (spec `files-previews`, "The web asks gently"): only rows in
 * view are asked, at most 12 at a time, top first.
 */
import { waitFor } from "@testing-library/dom";
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { FileNode } from "../src/api.ts";
import { mount } from "./mount.ts";
import { createPreviews } from "../src/previews.ts";
import {
  HOME,
  SETTINGS,
  SPACES,
  fileId,
  filesContext,
  folder,
  node,
} from "./fixtures.ts";

/** Stands in for the browser's observer: a test says what is in view. */
const observers = new Set<FakeObserver>();
class FakeObserver {
  readonly watched = new Set<Element>();
  private readonly report: (entries: unknown[]) => void;
  constructor(report: (entries: unknown[]) => void) {
    this.report = report;
    observers.add(this);
  }
  observe(el: Element): void {
    this.watched.add(el);
  }
  unobserve(el: Element): void {
    this.watched.delete(el);
  }
  disconnect(): void {
    this.watched.clear();
  }
  show(el: Element, isIntersecting = true): void {
    if (this.watched.has(el)) this.report([{ target: el, isIntersecting }]);
  }
}
const scroll = (el: Element, into: boolean): void => {
  for (const observer of observers) observer.show(el, into);
};

let revoked: string[] = [];
let made = 0;
beforeEach(() => {
  revoked = [];
  made = 0;
  vi.stubGlobal("IntersectionObserver", FakeObserver);
  URL.createObjectURL = () => `blob:${String(++made)}`;
  URL.revokeObjectURL = (url: string) => void revoked.push(url);
});
afterEach(() => {
  observers.clear();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

const picture = (n: number, extra: Partial<FileNode> = {}): FileNode =>
  node(fileId(n), `IMG_${String(n)}.jpg`, {
    media_type: "image/jpeg",
    ...extra,
  });

/** A server whose answer to each file a test chooses; unanswered requests stay open. */
function server() {
  const asked: number[] = [];
  const open = new Map<number, (response: Response) => void>();
  const aborted: number[] = [];
  const fetch = (path: string, init?: RequestInit): Promise<Response> => {
    const n = Number(/files\/[^/]*?(\d{12})\/thumbnail/.exec(path)?.[1]);
    asked.push(n);
    return new Promise((resolve, reject) => {
      open.set(n, resolve);
      init?.signal?.addEventListener("abort", () => {
        aborted.push(n);
        reject(new DOMException("gone", "AbortError"));
      });
    });
  };
  const answer = async (
    n: number,
    status: number,
    headers: Record<string, string> = {},
  ) => {
    open.get(n)?.(
      new Response(status === 200 ? "webp" : null, { status, headers }),
    );
    await vi.advanceTimersByTimeAsync(0);
  };
  return {
    api: { fetch, mediaUrl: (path: string) => path },
    asked,
    answer,
    aborted,
  };
}

/** Rows for `items`, all watched; `top` places each one. */
function rows(
  previews: ReturnType<typeof createPreviews>,
  items: readonly FileNode[],
) {
  return items.map((item, i) => {
    const el = document.createElement("div");
    el.getBoundingClientRect = () => ({ top: i * 48, left: 0 }) as DOMRect;
    document.body.append(el);
    return { el, item, leave: previews.watch(item)(el) };
  });
}

/** The row at `index`, which the test made. */
function at<T>(found: readonly T[], index = 0): T {
  const one = found[index];
  if (one === undefined) throw new Error(`no row ${String(index)}`);
  return one;
}

const many = (count: number) =>
  Array.from({ length: count }, (_, i) => picture(i + 1));
const range = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => from + i);

/** How long a row stays in view before it is asked for. */
const STAY = 150;

it("asks_only_about_the_pictures_in_view", async () => {
  vi.useFakeTimers();
  const { api, asked } = server();
  const previews = createPreviews(api);
  const song = node(fileId(9), "song.m4a", { media_type: "audio/mp4" });
  const mounted = picture(8, { origin: "external" });
  const shown = rows(previews, [picture(1), picture(2), song, mounted]);

  for (const { el } of shown.slice(1)) scroll(el, true);
  await vi.advanceTimersByTimeAsync(STAY);

  expect(asked).toEqual([2]);
});

it("asks_about_12_of_60_new_pictures_top_first", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const shown = rows(previews, many(60));

  // Reported bottom up: the order of the view decides, not the order of the reports.
  for (const { el } of [...shown].reverse()) scroll(el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  expect(asked).toEqual(range(1, 12));

  await answer(1, 200);
  expect(asked).toEqual(range(1, 13));
  expect(previews.url(at(shown).item)).toBe("blob:1");
});

it("asks_nothing_about_rows_that_fly_past", async () => {
  vi.useFakeTimers();
  const { api, asked } = server();
  const previews = createPreviews(api);
  const shown = rows(previews, many(40));
  for (const row of shown) {
    scroll(row.el, true);
    await vi.advanceTimersByTimeAsync(70);
    if (row !== at(shown, 39)) scroll(row.el, false);
  }
  expect(asked).toEqual([]);
  await vi.advanceTimersByTimeAsync(79);
  expect(asked).toEqual([]);
  await vi.advanceTimersByTimeAsync(1);
  expect(asked).toEqual([40]);
  previews.destroy();
});

it("asks_once_about_a_row_that_stays", async () => {
  vi.useFakeTimers();
  const { api, asked } = server();
  const previews = createPreviews(api);
  scroll(at(rows(previews, [picture(1)])).el, true);
  await vi.advanceTimersByTimeAsync(STAY - 1);
  expect(asked).toEqual([]);
  await vi.advanceTimersByTimeAsync(60_000);
  expect(asked).toEqual([1]);
  previews.destroy();
});

it("a_row_that_comes_back_waits_anew", async () => {
  vi.useFakeTimers();
  const { api, asked } = server();
  const previews = createPreviews(api);
  const { el } = at(rows(previews, [picture(1)]));
  scroll(el, true);
  await vi.advanceTimersByTimeAsync(100);
  scroll(el, false);
  await vi.advanceTimersByTimeAsync(10);
  scroll(el, true);
  await vi.advanceTimersByTimeAsync(STAY - 1);
  expect(asked).toEqual([]);
  await vi.advanceTimersByTimeAsync(1);
  expect(asked).toEqual([1]);
  previews.destroy();
});

it("asks_nothing_once_the_list_is_gone", async () => {
  vi.useFakeTimers();
  const { api, asked } = server();
  const previews = createPreviews(api);
  scroll(at(rows(previews, [picture(1)])).el, true);
  previews.destroy();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(asked).toEqual([]);
});

it("waits_as_long_as_the_server_says", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  for (const { el } of rows(previews, many(1))) scroll(el, true);
  await vi.advanceTimersByTimeAsync(STAY);

  await answer(1, 202, { "retry-after": "3" });
  await vi.advanceTimersByTimeAsync(2999);
  expect(asked).toEqual([1]);

  await vi.advanceTimersByTimeAsync(1);
  expect(asked).toEqual([1, 1]);
});

it("pauses_on_429_and_goes_on_afterwards", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  for (const { el } of rows(previews, many(14))) scroll(el, true);
  await vi.advanceTimersByTimeAsync(STAY);

  await answer(1, 429, { "retry-after": "20" });
  await answer(2, 200);
  await vi.advanceTimersByTimeAsync(19_999);
  expect(asked).toEqual(range(1, 12));

  await vi.advanceTimersByTimeAsync(1);
  expect(asked.slice(12)).toEqual([1, 13]);
});

it("stops_asking_when_a_row_leaves_and_releases_its_picture", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const shown = rows(previews, many(2));
  const [first, second] = [at(shown), at(shown, 1)];
  scroll(first.el, true);
  scroll(second.el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  await answer(1, 200);
  await answer(2, 202, { "retry-after": "3" });

  scroll(first.el, false);
  second.leave?.();
  await vi.advanceTimersByTimeAsync(10_000);

  expect(revoked).toEqual(["blob:1"]);
  expect(previews.url(first.item)).toBeUndefined();
  expect(asked).toEqual([1, 2]);
});

it("aborts_a_request_whose_row_left", async () => {
  vi.useFakeTimers();
  const { api, aborted } = server();
  const previews = createPreviews(api);
  const row = at(rows(previews, many(1)));
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);

  scroll(row.el, false);
  await vi.advanceTimersByTimeAsync(STAY);

  expect(aborted).toEqual([1]);
});

it("a_pdf_row_asks_for_its_first_page", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const row = at(
    rows(previews, [
      node(fileId(1), "Letter.pdf", { media_type: "application/pdf" }),
    ]),
  );
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  await answer(1, 200);

  expect(asked).toEqual([1]);
  expect(previews.url(row.item)).toBe("blob:1");
});

it("a_video_row_asks_for_its_picture", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const row = at(
    rows(previews, [
      node(fileId(1), "Harbour.mov", { media_type: "video/quicktime" }),
    ]),
  );
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  await answer(1, 200);

  expect(asked).toEqual([1]);
  expect(previews.url(row.item)).toBe("blob:1");
});

it.each([404, 507])(
  "keeps_the_icon_and_does_not_ask_again_after_%i",
  async (status) => {
    vi.useFakeTimers();
    const { api, asked, answer } = server();
    const previews = createPreviews(api);
    const row = at(rows(previews, many(1)));
    scroll(row.el, true);
    await vi.advanceTimersByTimeAsync(STAY);
    await answer(1, status);

    scroll(row.el, false);
    await vi.advanceTimersByTimeAsync(STAY);
    scroll(row.el, true);
    await vi.advanceTimersByTimeAsync(10_000);

    expect(previews.url(row.item)).toBeUndefined();
    expect(asked).toEqual([1]);
  },
);

it.each([500, 401])(
  "shows_the_picture_after_a_request_that_failed_with_%i",
  async (status) => {
    vi.useFakeTimers();
    const { api, asked, answer } = server();
    const previews = createPreviews(api);
    const row = at(rows(previews, many(1)));
    scroll(row.el, true);
    await vi.advanceTimersByTimeAsync(STAY);
    await answer(1, status);

    await vi.advanceTimersByTimeAsync(29_000);
    expect(asked).toEqual([1]);
    await vi.advanceTimersByTimeAsync(1_000);
    await answer(1, 200);

    expect(asked).toEqual([1, 1]);
    expect(previews.url(row.item)).toBe("blob:1");
  },
);

it("gives_up_after_3_tries_and_tries_anew_when_the_row_comes_back", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const row = at(rows(previews, many(1)));
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  for (let i = 0; i < 3; i += 1) {
    await answer(1, 502);
    await vi.advanceTimersByTimeAsync(30_000);
  }
  await vi.advanceTimersByTimeAsync(300_000);
  expect(asked).toEqual([1, 1, 1]);

  scroll(row.el, false);
  await vi.advanceTimersByTimeAsync(STAY);
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);

  expect(asked).toEqual([1, 1, 1, 1]);
});

it("keeps_a_picture_whose_row_is_drawn_again", async () => {
  vi.useFakeTimers();
  const { api, asked, answer } = server();
  const previews = createPreviews(api);
  const row = at(rows(previews, many(1)));
  scroll(row.el, true);
  await vi.advanceTimersByTimeAsync(STAY);
  await answer(1, 200);

  row.leave?.();
  previews.watch({ ...row.item })(row.el);
  // Still there, without the wait for a new one.
  expect(previews.url(row.item)).toBe("blob:1");
  await vi.advanceTimersByTimeAsync(STAY);

  expect(revoked).toEqual([]);
  expect(asked).toEqual([1]);
});

it.each(["list", "grid"])(
  "a_preview_in_the_%s_keeps_the_type_of_its_file",
  async (view) => {
    localStorage.clear();
    const el = document.createElement("div");
    document.body.append(el);
    const items = [
      picture(1),
      node(fileId(2), "notes.txt", { media_type: "text/plain" }),
    ];
    const ctx = filesContext({
      route: `/folder/${HOME}`,
      api: {
        ...SPACES,
        ...folder(node(HOME, ""), items),
        [SETTINGS]: { household: {}, account: { default_view: view } },
        [`GET /api/files/v1/files/0190aa00-0000-7000-8000-000000000001/thumbnail?v=1`]:
          new Response("webp", {
            headers: { "content-type": "image/webp" },
          }),
      },
    });
    const handle = mount(el, ctx);
    const place = view === "list" ? ".badge" : ".glyph";
    const badge = await waitFor(() => {
      const found = el.querySelector<HTMLElement>(
        `.items.${view} [data-node="${fileId(1)}"] ${place}`,
      );
      if (!found || ![...observers].some((o) => o.watched.has(found)))
        throw new Error("not watched");
      return found;
    });
    const icon = badge.querySelector("use")?.getAttribute("href");
    expect(icon).toMatch(/#icon-photos$/);

    scroll(badge, true);
    flushSync();

    await waitFor(() => {
      expect(badge.querySelector("img")?.getAttribute("src")).toBe("blob:1");
    });
    expect(badge.querySelector("img")?.getAttribute("alt")).toBe("");
    expect(
      [...badge.querySelectorAll("use")].map((use) => use.getAttribute("href")),
    ).toEqual([icon]);
    expect(badge.querySelector(".type")?.getAttribute("aria-hidden")).toBe(
      "true",
    );
    expect(
      el
        .querySelector(`[data-node="${fileId(1)}"]`)
        ?.textContent.match(/Image/g),
    ).toHaveLength(1);
    const note = el.querySelector(`[data-node="${fileId(2)}"]`);
    expect(note?.querySelector("img, .type")).toBeNull();
    expect(note?.textContent.match(/Text/g)).toHaveLength(1);
    await handle.unmount();
  },
);
