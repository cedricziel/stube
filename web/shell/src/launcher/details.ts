/**
 * What a search row can say beyond its title: the subtitle the search sent and, for the types
 * listed here, a second line and a picture asked of the module that owns the object. This is
 * the one place that knows module routes; other apps' results work as they are.
 */
import { resultLine } from "./line.ts";
import { texts } from "../texts/index.ts";
import type { ModuleContext } from "@stube/sdk";
import {
  createApiClient,
  type ApiAnswer,
  type ApiClient,
} from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

export type Hit = Pick<
  components["schemas"]["SearchItem"],
  | "id"
  | "type"
  | "title"
  | "icon"
  | "deep_link"
  | "snippet"
  | "subtitle"
  | "in_own_space"
  | "shared_space"
  | "line"
>;

export interface Detail {
  readonly line?: string | undefined;
  readonly picture?: string | undefined;
  /** How long a song plays, at the end of its row. */
  readonly length?: string | undefined;
}

type Api = Pick<ModuleContext["api"], "fetch" | "mediaUrl">;
type Locale = string | readonly string[];

type Send<Data> = (
  client: ApiClient<paths>,
  signal: AbortSignal,
) => Promise<ApiAnswer<Data>>;

interface Ask {
  readonly api: Api;
  readonly locale: Locale;
  /** An answer, asked once per `key`. */
  get<Data>(key: string, send: Send<Data>): Promise<Data>;
}

interface Kind {
  /** A picture tile, or a card with a cover; anything else is a plain row. */
  readonly shape?: "tile" | "card";
  /** Whether the answer adds to the line the search sent, instead of standing in for it. */
  readonly adds?: true;
  /** A picture known from the hit alone, shown before anything is asked. */
  picture?(hit: Hit, api: Api): string;
  detail(hit: Hit, ask: Ask): Promise<Detail>;
}

/** Requests for details running at once. */
const AT_ONCE = 4;

const uuid = (id: string): string => id.slice(id.lastIndexOf(":") + 1);

const thumbnail = (api: Api, asset: string): string =>
  api.mediaUrl(
    // eslint-disable-next-line stube/generated-client -- the browser loads the picture itself
    `/api/photos/v1/assets/${encodeURIComponent(uuid(asset))}/thumbnail/thumb`,
  );

const photo: Kind = {
  shape: "tile",
  picture: (hit, api) => thumbnail(api, hit.id),
  async detail(hit, ask) {
    const { taken_local } = await ask.get(hit.id, (client, signal) =>
      client.GET("/api/photos/v1/assets/{id}", {
        params: { path: { id: uuid(hit.id) } },
        signal,
      }),
    );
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

const album: Kind = {
  shape: "card",
  async detail(hit, ask) {
    // One list answers for every album shown; an album's own answer has no count.
    const { items } = await ask.get("albums", (client, signal) =>
      client.GET("/api/photos/v1/albums", {
        params: { query: { filter: "all", limit: 200 } },
        signal,
      }),
    );
    const found = items.find((item) => item.id === hit.id);
    if (!found) return {};
    const t = texts().launcher;
    const parts = [t.items(found.count)];
    if (found.role !== "owner" && found.owner) {
      const members = await ask.get("members", (client, signal) =>
        client.GET("/api/v1/household/members", { signal }),
      );
      const name = members.items.find((m) => m.id === found.owner);
      if (name) parts.push(t.sharedBy(name.display_name));
    }
    return {
      line: parts.join(" · "),
      picture: found.cover ? thumbnail(ask.api, found.cover) : undefined,
    };
  },
};

/** Milliseconds as `m:ss`, with hours in front once there are any, as the Music player says it. */
function clock(ms: number): string {
  const whole = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor(whole / 60) % 60;
  const start = hours ? `${String(hours)}:${two(minutes)}` : String(minutes);
  return `${start}:${two(whole % 60)}`;
}

const song: Kind = {
  adds: true,
  async detail(hit, ask) {
    const { duration_ms } = await ask.get(hit.id, (client, signal) =>
      client.GET("/api/music/v1/tracks/{id}", {
        params: { path: { id: hit.id } },
        signal,
      }),
    );
    return duration_ms ? { length: clock(duration_ms) } : {};
  },
};

const KINDS: Readonly<Record<string, Kind>> = {
  "photos/asset": photo,
  "photos/album": album,
  "music/track": song,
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
  readonly #client: ApiClient<paths>;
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
    this.#client = createApiClient<paths>(api);
    this.#locale = locale;
    this.#found = found;
  }

  of(hit: Hit): Detail {
    const line = resultLine(hit, this.#locale);
    const sent = line ? { line } : {};
    const found = this.#found.get(hit.id);
    return KINDS[hit.type]?.adds ? { ...sent, ...found } : (found ?? sent);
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
    if (!kind || (hit.subtitle && !kind.adds)) return;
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
        get: (key, send) => this.#get(key, send, signal),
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

  #get<Data>(
    key: string,
    send: Send<Data>,
    signal: AbortSignal,
  ): Promise<Data> {
    let answer = this.#asked.get(key) as Promise<Data> | undefined;
    if (!answer) {
      answer = this.#send(send, signal);
      this.#asked.set(key, answer);
      // An abandoned question may be asked again; a refused one stays refused.
      answer.catch(() => {
        if (signal.aborted) this.#asked.delete(key);
      });
    }
    return answer;
  }

  async #send<Data>(send: Send<Data>, signal: AbortSignal): Promise<Data> {
    while (this.#running >= AT_ONCE) {
      await new Promise<void>((resolve) => this.#waiting.push(resolve));
      signal.throwIfAborted();
    }
    this.#running += 1;
    try {
      return (await send(this.#client, signal)).data as Data;
    } finally {
      this.#running -= 1;
      this.#waiting.shift()?.();
    }
  }
}
