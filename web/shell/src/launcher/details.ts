/**
 * What a search row can say beyond its title: the subtitle the search sent and, for the types
 * listed here, a second line and a picture asked of the module that owns the object. This is
 * the one place that knows module routes; other apps' results work as they are.
 */
import { texts } from "../texts/index.ts";
import type { ModuleContext } from "@stube/sdk";

export interface Hit {
  id: string;
  type: string;
  title: string;
  icon: string;
  deep_link: string;
  snippet: string;
  subtitle?: string;
}

export interface Detail {
  readonly line?: string | undefined;
  readonly picture?: string | undefined;
}

type Api = Pick<ModuleContext["api"], "fetch" | "mediaUrl">;
type Locale = string | readonly string[];

interface Ask {
  readonly api: Api;
  readonly locale: Locale;
  /** A JSON answer, asked once per path. */
  get(path: string): Promise<unknown>;
}

interface Kind {
  /** A picture tile, or a card with a cover; a type not listed is a plain row. */
  readonly shape: "tile" | "card";
  /** A picture known from the hit alone, shown before anything is asked. */
  picture?(hit: Hit, api: Api): string;
  detail(hit: Hit, ask: Ask): Promise<Detail>;
}

/** Requests for details running at once. */
const AT_ONCE = 4;

const uuid = (id: string): string =>
  encodeURIComponent(id.slice(id.lastIndexOf(":") + 1));

const thumbnail = (api: Api, asset: string): string =>
  api.mediaUrl(`/api/photos/v1/assets/${uuid(asset)}/thumbnail/thumb`);

const photo: Kind = {
  shape: "tile",
  picture: (hit, api) => thumbnail(api, hit.id),
  async detail(hit, ask) {
    const { taken_local } = (await ask.get(
      `/api/photos/v1/assets/${uuid(hit.id)}`,
    )) as { taken_local?: string };
    if (!taken_local) return {};
    // The camera's wall clock: read and written as UTC, so no time zone moves it.
    const taken = new Date(`${taken_local.slice(0, 19)}Z`);
    return {
      line: new Intl.DateTimeFormat(ask.locale, {
        // Short enough to stand under a picture.
        dateStyle: "medium",
        timeZone: "UTC",
      }).format(taken),
    };
  },
};

interface Album {
  id: string;
  count?: number;
  cover: string | null;
  role: string;
  owner?: string | null;
}

const album: Kind = {
  shape: "card",
  async detail(hit, ask) {
    // One list answers for every album shown; an album's own answer has no count.
    const { items } = (await ask.get(
      "/api/photos/v1/albums?filter=all&limit=200",
    )) as { items: Album[] };
    const found = items.find((item) => item.id === hit.id);
    if (found?.count === undefined) return {};
    const t = texts().launcher;
    const parts = [t.items(found.count)];
    if (found.role !== "owner" && found.owner) {
      const members = (await ask.get("/api/v1/household/members")) as {
        items: { id: string; display_name: string }[];
      };
      const name = members.items.find((m) => m.id === found.owner);
      if (name) parts.push(t.sharedBy(name.display_name));
    }
    return {
      line: parts.join(" · "),
      picture: found.cover ? thumbnail(ask.api, found.cover) : undefined,
    };
  },
};

const KINDS: Readonly<Record<string, Kind>> = {
  "photos/asset": photo,
  "photos/album": album,
};

export const shapeOf = (type: string): Kind["shape"] | null =>
  KINDS[type]?.shape ?? null;

/** Whether a hit is a note: a Markdown file, which Files opens as one. */
export const isNote = (hit: Hit): boolean =>
  hit.type === "files/file" && /\.(md|markdown)$/i.test(hit.title);

/** A path split before its last folder, so that one stays readable when the line is cut. */
export function splitPath(
  line: string,
): readonly [above: string, last: string] {
  const at = line.lastIndexOf(" › ");
  return at < 0 ? ["", line] : [line.slice(0, at), line.slice(at + 3)];
}

/**
 * The details of one open launcher: kept while it lives, asked a few at a time, only once
 * typing has paused, and dropped from the queue when the query changes.
 */
export class Details {
  readonly #api: Api;
  readonly #locale: Locale;
  readonly #found: Map<string, Detail>;
  readonly #asked = new Map<string, Promise<unknown>>();
  readonly #wanted = new Set<string>();
  readonly #waiting: (() => void)[] = [];
  #running = 0;
  #run = new AbortController();
  #paused: Promise<void> = Promise.resolve();

  /** `found` may be a reactive map, so that rows are drawn again as answers arrive. */
  constructor(api: Api, locale: Locale, found = new Map<string, Detail>()) {
    this.#api = api;
    this.#locale = locale;
    this.#found = found;
  }

  of(hit: Hit): Detail {
    return (
      this.#found.get(hit.id) ?? (hit.subtitle ? { line: hit.subtitle } : {})
    );
  }

  picture(hit: Hit): string | null {
    return (
      KINDS[hit.type]?.picture?.(hit, this.#api) ?? this.of(hit).picture ?? null
    );
  }

  /** Holds back new requests for `ms`, for as long as someone is typing. */
  hold(ms: number): void {
    this.#paused = new Promise((resolve) => setTimeout(resolve, ms));
  }

  /** Asks about a hit that is on screen. */
  want(hit: Hit): void {
    const kind = KINDS[hit.type];
    if (!kind || hit.subtitle) return;
    if (this.#found.has(hit.id) || this.#wanted.has(hit.id)) return;
    this.#wanted.add(hit.id);
    void this.#ask(hit, kind);
  }

  /** Drops what is queued and running; what was answered stays. */
  cancel(): void {
    this.#run.abort();
    this.#run = new AbortController();
    this.#wanted.clear();
    for (const next of this.#waiting.splice(0)) next();
  }

  async #ask(hit: Hit, kind: Kind): Promise<void> {
    const { signal } = this.#run;
    // Read through a call: the signal changes while the answers are awaited.
    const stale = () => signal.aborted;
    await this.#paused;
    if (signal.aborted) return;
    try {
      const detail = await kind.detail(hit, {
        api: this.#api,
        locale: this.#locale,
        get: (path) => this.#get(path, signal),
      });
      if (!stale()) this.#keep(hit.id, detail);
    } catch {
      // Refused, gone or unreachable: the row stays plain, and is not asked again.
      if (!stale()) this.#keep(hit.id, {});
    }
  }

  #keep(id: string, detail: Detail): void {
    this.#found.set(id, detail);
  }

  #get(path: string, signal: AbortSignal): Promise<unknown> {
    let answer = this.#asked.get(path);
    if (!answer) {
      answer = this.#fetch(path, signal);
      this.#asked.set(path, answer);
      // An abandoned question may be asked again; a refused one stays refused.
      answer.catch(() => {
        if (signal.aborted) this.#asked.delete(path);
      });
    }
    return answer;
  }

  async #fetch(path: string, signal: AbortSignal): Promise<unknown> {
    while (this.#running >= AT_ONCE) {
      await new Promise<void>((resolve) => this.#waiting.push(resolve));
      signal.throwIfAborted();
    }
    this.#running += 1;
    try {
      const response = await this.#api.fetch(path, { signal });
      if (!response.ok)
        throw new Error(`no details: ${String(response.status)}`);
      return await response.json();
    } finally {
      this.#running -= 1;
      this.#waiting.shift()?.();
    }
  }
}
