/**
 * The small previews of the pictures, PDFs and videos in view (spec `files-previews`, design D3): at most
 * {@link MOST} are waited for, top of the view first, and a row that leaves is forgotten.
 */
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { SvelteMap } from "svelte/reactivity";
import { type FileNode, pathId } from "./api.ts";

/** The most pictures waited for at once. */
const MOST = 12;
/** The pause, in seconds, when an answer names none. */
const WAIT = 3;
/** The pause, in seconds, after a request that failed. */
const RETRY_WAIT = 30;
/** The most failed requests for a picture while it stays in view. */
const TRIES = 3;
/** How long, in milliseconds, a row stays in view before its picture is asked for. */
const STAY = 150;
/** The types of photos, the only ones a share link gets previews of. */
export const PHOTOS: ReadonlySet<string> = new Set(
  ["jpeg", "png", "webp", "gif", "avif", "heic", "heif"].map(
    (type) => `image/${type}`,
  ),
);
/** The types the server makes previews of. */
const TYPES: ReadonlySet<string> = new Set([
  ...PHOTOS,
  "application/pdf",
  ...["mp4", "quicktime", "x-m4v", "3gpp", "webm", "x-matroska"].map(
    (type) => `video/${type}`,
  ),
]);

/** The problems that say no picture or text can be made. */
const NOTHING_MADE = new Set([
  "urn:stube:problem:files:no-preview",
  "urn:stube:problem:files:no-text",
  "urn:stube:problem:insufficient-storage",
]);

interface Entry {
  readonly path: string;
  /** The elements in view that show this picture. */
  readonly shown: Set<Element>;
  /** Set while the picture is waited for, one of the {@link MOST}. */
  request: AbortController | undefined;
  timer: ReturnType<typeof setTimeout> | undefined;
  /** The requests that failed; a picture that comes into view again starts over. */
  failed: number;
  /** Set once its row has not just flown past. */
  stayed: boolean;
}

/** A new version of a file is another picture. */
const keyOf = (item: FileNode): string =>
  `${item.id}@${item.blake3 ?? String(item.version)}`;

const previewed = (item: FileNode, types: ReadonlySet<string>): boolean =>
  item.kind === "file" &&
  item.origin === "managed" &&
  types.has(item.media_type?.split(";")[0]?.trim().toLowerCase() ?? "");

/** A new version of a file is another address, so a cached picture is never an old one. */
const pathOf = (
  item: Pick<FileNode, "id"> & { readonly version: number | string },
): string =>
  // eslint-disable-next-line stube/generated-client -- the answer is a picture
  `/api/files/v1/files/${pathId(item.id)}/thumbnail?v=${encodeURIComponent(item.version)}`;

const seconds = (response: Response | undefined, otherwise = WAIT): number =>
  Number(response?.headers.get("retry-after")) || otherwise;

/**
 * What the server makes of one open file, asked for until it is there; null when nothing can be
 * made. Lost access and other failures are thrown.
 */
export async function madeByServer(
  api: ApiAccess,
  path: string,
  signal: AbortSignal,
): Promise<Response | null> {
  for (;;) {
    const response = await api.fetch(path, { signal });
    if (response.status === 200) return response;
    if (response.status !== 202 && response.status !== 429) {
      const problem = await ProblemError.fromResponse(response);
      if (problem && NOTHING_MADE.has(problem.type)) return null;
      throw (
        problem ?? new Error(`The preview answered ${String(response.status)}`)
      );
    }
    await pause(seconds(response), signal);
  }
}

/** The large picture of one open file, or null. */
export async function pictureOf(
  api: ApiAccess,
  item: Parameters<typeof pathOf>[0],
  signal: AbortSignal,
): Promise<Blob | null> {
  return (
    (await madeByServer(api, `${pathOf(item)}&size=large`, signal))?.blob() ??
    null
  );
}

const pause = (wait: number, signal: AbortSignal): Promise<void> =>
  new Promise((resolve, reject) => {
    const timer = setTimeout(resolve, wait * 1000);
    signal.addEventListener(
      "abort",
      () => {
        clearTimeout(timer);
        reject(new DOMException("The viewer closed", "AbortError"));
      },
      { once: true },
    );
  });

export function createPreviews(api: ApiAccess, types = TYPES) {
  const urls = new SvelteMap<string, string>();
  const entries = new Map<string, Entry>();
  /** Pictures that answered there is nothing to show, or no room to make it. */
  const none = new Set<string>();
  const keys = new WeakMap<Element, { key: string; path: string }>();
  let pausedUntil = 0;
  let resume: ReturnType<typeof setTimeout> | undefined;

  const observer =
    typeof IntersectionObserver === "undefined"
      ? undefined
      : new IntersectionObserver((reports) => {
          for (const { target, isIntersecting } of reports) {
            const found = keys.get(target);
            if (!found) continue;
            if (isIntersecting) enter(target, found);
            else leave(target, found.key);
          }
          schedule();
        });

  let scheduled = false;
  /** Asks once the rows reported in this turn have stayed for {@link STAY}, top of the view first. */
  function schedule(): void {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      const shown = [...entries.values()];
      setTimeout(() => {
        for (const entry of shown) entry.stayed = true;
        pump();
      }, STAY);
    });
  }

  function enter(
    el: Element,
    { key, path }: { key: string; path: string },
  ): void {
    const entry = entries.get(key) ?? {
      path,
      shown: new Set<Element>(),
      request: undefined,
      timer: undefined,
      failed: 0,
      stayed: false,
    };
    entry.shown.add(el);
    entries.set(key, entry);
  }

  function leave(el: Element, key: string): void {
    entries.get(key)?.shown.delete(el);
    // A row that is only drawn again is back before this runs.
    queueMicrotask(() => {
      const entry = entries.get(key);
      if (!entry || entry.shown.size > 0) return;
      stop(entry);
      entries.delete(key);
      const url = urls.get(key);
      if (url !== undefined) URL.revokeObjectURL(url);
      urls.delete(key);
      pump();
    });
  }

  function stop(entry: Entry): void {
    clearTimeout(entry.timer);
    entry.request?.abort();
    entry.request = undefined;
  }

  const top = (entry: Entry): { top: number; left: number } =>
    [...entry.shown][0]?.getBoundingClientRect() ?? { top: 0, left: 0 };

  function pump(): void {
    if (Date.now() < pausedUntil) return;
    const free =
      MOST - [...entries.values()].filter((entry) => entry.request).length;
    if (free <= 0) return;
    const wanted = ([key, entry]: [string, Entry]): boolean =>
      entry.stayed &&
      !entry.request &&
      entry.shown.size > 0 &&
      entry.failed < TRIES &&
      !urls.has(key) &&
      !none.has(key);
    const next = [...entries]
      .filter(wanted)
      .map(([key, entry]) => ({ key, entry, at: top(entry) }))
      .sort((a, b) => a.at.top - b.at.top || a.at.left - b.at.left);
    for (const { key, entry } of next.slice(0, free)) {
      entry.request = new AbortController();
      void ask(key, entry, entry.request.signal);
    }
  }

  async function ask(
    key: string,
    entry: Entry,
    signal: AbortSignal,
  ): Promise<void> {
    let response: Response | undefined;
    let image: Blob | undefined;
    try {
      response = await api.fetch(entry.path, { signal });
      if (response.status === 200) image = await response.blob();
    } catch {
      response = undefined;
    }
    if (signal.aborted) return;
    if (response?.status === 202) {
      entry.timer = setTimeout(
        () => {
          // Paused meanwhile: give the place back and wait with the others.
          if (Date.now() < pausedUntil) entry.request = undefined;
          else void ask(key, entry, signal);
        },
        seconds(response) * 1000,
      );
      return;
    }
    entry.request = undefined;
    if (response?.status === 429) pause(seconds(response));
    else if (image) urls.set(key, URL.createObjectURL(image));
    else if (response?.status === 404 || response?.status === 507)
      none.add(key);
    else {
      // A lost connection, an ended session or a restarting server passes.
      entry.failed += 1;
      pause(seconds(response, RETRY_WAIT));
    }
    pump();
  }

  function pause(wait: number): void {
    // A short pause never cuts a longer one.
    pausedUntil = Math.max(pausedUntil, Date.now() + wait * 1000);
    clearTimeout(resume);
    resume = setTimeout(pump, pausedUntil - Date.now());
  }

  return {
    /** The picture to show for `item`, once it is there. */
    url: (item: FileNode): string | undefined => urls.get(keyOf(item)),
    /** Attaches to the element that shows `item`; items without previews are left alone. */
    watch:
      (item: FileNode) =>
      (el: Element): (() => void) | undefined => {
        if (!previewed(item, types)) return undefined;
        const found = {
          key: keyOf(item),
          path: pathOf(item),
        };
        keys.set(el, found);
        // Known already: the same picture drawn again stays.
        if (entries.has(found.key)) enter(el, found);
        if (observer) observer.observe(el);
        else {
          enter(el, found);
          schedule();
        }
        return () => {
          observer?.unobserve(el);
          keys.delete(el);
          leave(el, found.key);
        };
      },
    destroy: (): void => {
      observer?.disconnect();
      clearTimeout(resume);
      for (const entry of entries.values()) stop(entry);
      entries.clear();
      for (const url of urls.values()) URL.revokeObjectURL(url);
      urls.clear();
    },
  };
}

export type Previews = ReturnType<typeof createPreviews>;
