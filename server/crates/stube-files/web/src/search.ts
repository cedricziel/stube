/**
 * Searching Files from the window (spec `files-web-search`): the route that keeps the query,
 * the request, the typing delay and the place of each hit. No markup and no framework here;
 * the window shows what `FileSearch` reports.
 *
 * The query is the person's text. It goes to the search route and into the window's URL, and
 * nowhere else: nothing here logs it, and a failure reports only the server's problem.
 */
import { type ApiAccess, ProblemError, type Route } from "@stube/sdk";
import { type FileNode, type Space, getPath, toProblem } from "./api.ts";
import { clientOf, type Schemas } from "./client.ts";
import { withOwner } from "./shared-space.ts";
import type { FilesTexts } from "./texts/files.ts";
import type { FrameTexts } from "./texts/frame-en.ts";

/** The fewest characters a search needs; the launcher starts there too. */
export const MIN_CHARS = 2;
/** Milliseconds after the last keystroke before a search is sent. */
export const TYPING_DELAY = 200;
/** Places looked up at once. */
const LOCATIONS_AT_ONCE = 4;
/** Milliseconds a place found is trusted: a move or a rename elsewhere shows after this. */
const PLACE_TTL = 30_000;

const SEARCH_ROUTE = "/search";
const FOLDER_ID = /^stube:files:folder:[0-9a-f-]{36}$/;

/** A window route holding the query, and optionally the folder it is limited to. */
export function searchPath(text: string, folder: string | null): string {
  const query = new URLSearchParams();
  if (text !== "") query.set("q", text);
  if (folder !== null) query.set("in", folder);
  const rest = query.toString();
  return rest === "" ? SEARCH_ROUTE : `${SEARCH_ROUTE}?${rest}`;
}

/** What `route` searches for, or null when it is not the search route. */
export function parseSearchRoute(
  route: Pick<Route, "path" | "query">,
): { readonly text: string; readonly folder: string | null } | null {
  if (route.path !== SEARCH_ROUTE) return null;
  const scope = route.query.get("in");
  return {
    text: route.query.get("q") ?? "",
    folder: scope !== null && FOLDER_ID.test(scope) ? scope : null,
  };
}

/** One search hit with the place it lives in. */
export interface Row {
  readonly id: string;
  readonly kind: "file" | "folder";
  readonly name: string;
  readonly mime: string | null;
  readonly modified_at: string;
  /**
   * The text found in the file, as text and only for a hit whose name does not hold every
   * word typed; empty otherwise.
   */
  readonly text: string;
  /** Where it is, such as `Home / Docs`; null until known, and when it could not be found. */
  readonly location: string | null;
  /**
   * The folder it is in, to open it; null while the place is unknown, and when nothing above
   * it is visible (it is then among Shared with me).
   */
  readonly parent: string | null;
}

/** Where a hit was found to be, and when. */
interface Place {
  readonly location: string;
  readonly parent: string | null;
  readonly at: number;
}

export interface SearchState {
  /**
   * `idle` without text, `short` below {@link MIN_CHARS}, `loading` until the first page is
   * there, `done` with the rows (maybe none), `failed` with a problem.
   */
  readonly phase: "idle" | "short" | "loading" | "done" | "failed";
  /** The text as sent, trimmed. */
  readonly text: string;
  readonly folder: string | null;
  readonly rows: readonly Row[];
  /** More pages follow. */
  readonly more: boolean;
  readonly loadingMore: boolean;
  /** The last request for more failed. */
  readonly moreFailed: boolean;
  readonly problem: ProblemError | null;
  /** No hit for a text of exactly {@link MIN_CHARS} characters, which only whole words match. */
  readonly tryWholeWord: boolean;
}

const IDLE: SearchState = {
  phase: "idle",
  text: "",
  folder: null,
  rows: [],
  more: false,
  loadingMore: false,
  moreFailed: false,
  problem: null,
  tryWholeWord: false,
};

type Hit = Schemas["FilesSearchItem"];

async function searchFiles(
  api: ApiAccess,
  text: string,
  folder: string | null,
  cursor: string | null,
  signal: AbortSignal,
): Promise<Schemas["FilesSearchResponse"]> {
  const query = {
    q: text,
    ...(folder !== null && { folder }),
    ...(cursor !== null && { cursor }),
  };
  const { data } = await clientOf(api).GET("/api/files/v1/search", {
    params: { query },
    signal,
  });
  return data;
}

/** The words of a query a name has to hold: no exclusions, no `or`, split like the index. */
function wordsOf(text: string): string[] {
  return text
    .toLowerCase()
    .split(/\s+/)
    .filter((term) => term !== "" && term !== "or" && !term.startsWith("-"))
    .flatMap((term) => term.split(/[^\p{L}\p{N}]+/u))
    .filter((word) => word !== "");
}

/** The highlight marks of the server's snippet removed; what is left is shown as text. */
const plain = (snippet: string): string =>
  snippet
    .replace(/<\/?b>/gi, "")
    .replace(/\s+/g, " ")
    .trim();

function rowOf(
  hit: Hit,
  words: readonly string[],
  place: Place | undefined,
): Row {
  const name = hit.title.toLowerCase();
  const named = words.every((word) => name.includes(word));
  return {
    id: hit.id,
    kind: hit.type === "files/folder" ? "folder" : "file",
    name: hit.title,
    mime: hit.mime ?? null,
    modified_at: hit.updated_at,
    text: named ? "" : plain(hit.snippet),
    location: place?.location ?? null,
    parent: place?.parent ?? null,
  };
}

/**
 * Where a node is, from its ancestors as `getPath` answers them: from the highest folder the
 * caller may view down to its parent. Below a space's root the space is named; a path that
 * starts anywhere else is a shared one, and the folders above it stay unnamed.
 */
export function locationOf(
  ancestors: readonly FileNode[],
  spaces: readonly Space[],
  names: FilesTexts["places"],
): string {
  const [first, ...below] = ancestors;
  const space = spaces.find((s) => s.root === first?.id);
  if (first && space)
    return [space.name ?? names.home, ...below.map((n) => n.name)].join(" / ");
  if (first?.shared_space)
    return [
      names.shared,
      first.shared_space.owner ?? names.filesOf(undefined),
      ...below.map((n) => n.name),
    ].join(" / ");
  return ancestors.length === 0
    ? names.shared
    : `${names.shared} / … / ${ancestors.map((node) => node.name).join(" / ")}`;
}

export interface FileSearchOptions {
  readonly api: ApiAccess;
  /** The window's; when it aborts, nothing more is sent or reported. */
  readonly signal: AbortSignal;
  /** The spaces, for naming a location. */
  readonly spaces: () => readonly Space[];
  readonly onChange: (state: SearchState) => void;
  /** What the places are called. */
  readonly names: FilesTexts["places"];
  /** What a search without an answer says. */
  readonly unread: FrameTexts["unread"];
  readonly delay?: number;
}

/**
 * The search of one window: `query` is called as the text or the scope changes, and the
 * state follows. A newer query drops the older one's request and its answer.
 */
export class FileSearch {
  #state: SearchState = IDLE;
  #key: string | null = null;
  #run: AbortController | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #cursor: string | null = null;
  #words: readonly string[] = [];
  /** Places found, so a hit seen again is not asked for again until they are stale. */
  readonly #places = new Map<string, Place>();

  readonly #options: FileSearchOptions;

  constructor(options: FileSearchOptions) {
    this.#options = options;
    options.signal.addEventListener("abort", () => {
      this.#cancel();
    });
  }

  get state(): SearchState {
    return this.#state;
  }

  #set(patch: Partial<SearchState>): void {
    if (this.#options.signal.aborted) return;
    this.#state = { ...this.#state, ...patch };
    this.#options.onChange(this.#state);
  }

  #cancel(): void {
    clearTimeout(this.#timer);
    this.#run?.abort();
    this.#run = null;
  }

  /** Searches for `text`, below `folder` or everywhere; the same query again does nothing. */
  query(text: string, folder: string | null): void {
    const key = `${folder ?? ""}\u0000${text}`;
    if (key === this.#key || this.#options.signal.aborted) return;
    this.#key = key;
    this.#cancel();
    const trimmed = text.trim();
    const chars = Array.from(trimmed).length;
    if (chars < MIN_CHARS) {
      this.#state = IDLE;
      this.#set({
        phase: chars === 0 ? "idle" : "short",
        text: trimmed,
        folder,
      });
      return;
    }
    this.#set({
      phase: "loading",
      text: trimmed,
      folder,
      more: false,
      loadingMore: false,
      moreFailed: false,
      problem: null,
      tryWholeWord: false,
    });
    this.#timer = setTimeout(() => {
      void this.#first();
    }, this.#options.delay ?? TYPING_DELAY);
  }

  /** Searches the current query again at once, after a failure. */
  retry(): void {
    const { text, folder } = this.#state;
    if (this.#state.phase !== "failed") return;
    this.#cancel();
    this.#set({ phase: "loading", problem: null });
    void this.#first(text, folder);
  }

  /** Loads the next page. */
  more(): void {
    const state = this.#state;
    const run = this.#run;
    if (state.phase !== "done" || !state.more || state.loadingMore || !run)
      return;
    this.#set({ loadingMore: true, moreFailed: false });
    searchFiles(
      this.#options.api,
      state.text,
      state.folder,
      this.#cursor,
      run.signal,
    ).then(
      (page) => {
        if (run.signal.aborted) return;
        const seen = new Set(this.#state.rows.map((row) => row.id));
        const added = this.#rows(page.items.filter((hit) => !seen.has(hit.id)));
        this.#cursor = page.next_cursor ?? null;
        this.#set({
          rows: [...this.#state.rows, ...added],
          more: this.#cursor !== null,
          loadingMore: false,
        });
        this.#locate(run, added);
      },
      () => {
        if (!run.signal.aborted)
          this.#set({ loadingMore: false, moreFailed: true });
      },
    );
  }

  #rows(hits: readonly Hit[]): Row[] {
    return hits.map((hit) => rowOf(hit, this.#words, this.#fresh(hit.id)));
  }

  #fresh(id: string): Place | undefined {
    const place = this.#places.get(id);
    return place && Date.now() - place.at < PLACE_TTL ? place : undefined;
  }

  /**
   * Drops every place found and looks up those of the rows shown again: something moved or
   * was renamed, so the places may have changed.
   */
  forgetPlaces(): void {
    this.#places.clear();
    const run = this.#run;
    if (!run || run.signal.aborted || this.#state.rows.length === 0) return;
    const rows = this.#state.rows.map((row) => ({
      ...row,
      location: null,
      parent: null,
    }));
    this.#set({ rows });
    this.#locate(run, rows);
  }

  async #first(
    text = this.#state.text,
    folder = this.#state.folder,
  ): Promise<void> {
    const run = new AbortController();
    this.#run = run;
    this.#words = wordsOf(text);
    try {
      const page = await searchFiles(
        this.#options.api,
        text,
        folder,
        null,
        run.signal,
      );
      if (run.signal.aborted) return;
      this.#cursor = page.next_cursor ?? null;
      const rows = this.#rows(page.items);
      this.#set({
        phase: "done",
        rows,
        more: this.#cursor !== null,
        tryWholeWord:
          rows.length === 0 && Array.from(text).length === MIN_CHARS,
      });
      this.#locate(run, rows);
    } catch (error) {
      if (run.signal.aborted) return;
      this.#set({
        phase: "failed",
        rows: [],
        problem: toProblem(error, this.#options.unread),
      });
    }
  }

  /** Finds where each row is, four at a time; a place that cannot be found stays empty. */
  #locate(run: AbortController, rows: readonly Row[]): void {
    const queue = rows
      .filter((row) => row.location === null)
      .map((row) => row.id);
    const work = async (): Promise<void> => {
      for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
        try {
          const { api } = this.#options;
          const path = await getPath(api, id, run.signal);
          const ancestors = await withOwner(api, path, this.#options.spaces());
          if (run.signal.aborted) return;
          const place: Place = {
            location: locationOf(
              ancestors,
              this.#options.spaces(),
              this.#options.names,
            ),
            parent: ancestors.at(-1)?.id ?? null,
            at: Date.now(),
          };
          this.#places.set(id, place);
          this.#set({
            rows: this.#state.rows.map((row) =>
              row.id === id
                ? { ...row, location: place.location, parent: place.parent }
                : row,
            ),
          });
        } catch {
          // The row stays, without a place: it may be gone or moved since the search.
        }
      }
    };
    for (let i = 0; i < Math.min(LOCATIONS_AT_ONCE, queue.length); i += 1)
      void work();
  }
}
