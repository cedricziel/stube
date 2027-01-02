<script lang="ts">
  import { ProblemError } from "@stube/sdk";
  import { ICON_NAMES } from "@stube/tokens/icons";
  import { tick, untrack } from "svelte";
  import { MediaQuery, SvelteMap } from "svelte/reactivity";
  import type { Shell } from "../context/shell.ts";
  import { createApiClient } from "@stube/sdk/client";
  import type { components, paths } from "@stube/sdk/openapi";
  import {
    Button,
    Dialog,
    Icon,
    IconButton,
    RadioGroup,
    Spinner,
  } from "@stube/ui";
  import AppTile from "../apps/AppTile.svelte";
  import { type LauncherApp, filterApps } from "./apps.ts";
  import type { DynamicApps } from "./dynamic.ts";
  import { type Hit, Details, isNote, shapeOf, splitPath } from "./details.ts";
  import { titleOf } from "../place.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    open = $bindable(false),
    apps,
    discovery,
    shell,
    onopen,
    fullscreen = false,
  }: {
    open?: boolean;
    /** All apps to list, including session-discovered entries. */
    apps: readonly LauncherApp[];
    discovery: DynamicApps;
    shell: Pick<Shell, "api" | "locale" | "objects" | "windows">;
    /** Opens or focuses the chosen app. */
    onopen: (app: LauncherApp) => void;
    /** A full page with touch-sized rows, in compact mode. */
    fullscreen?: boolean;
  } = $props();

  $effect(() => {
    if (!open) return;
    untrack(() => {
      discovery.refresh();
    });
  });

  /** Wide enough for a panel, but without a key to close it: a phone held sideways, a tablet. */
  const finger = new MediaQuery("(pointer: coarse)");

  const ALBUM = "photos/album";
  const PHOTO = "photos/asset";
  /** What is asked for at first; of photos one page, so that their number is known. */
  const FIRST = { results: 8, albums: 4, photos: 100 };
  /** How many "More results" adds. */
  const STEP = 20;
  const LARGEST_PAGE = 100;
  /** The photos that stand beside everything else, before "Show all". */
  const BESIDE = 4;
  /** Stands before a path\'s last folder, its spaces included. */
  const MARK = " › ";
  const id = $props.id();
  let query = $state("");
  let field: HTMLInputElement | undefined = $state();
  let active = $state(0);
  let results = $state<Hit[]>([]);
  /** Albums whose name matches, asked for on their own so photos cannot crowd them out. */
  let albums = $state<Hit[]>([]);
  /** Every photo found, empty while only those among the results are known. */
  let photos = $state<Hit[]>([]);
  let morePhotos = $state(false);
  let moreAlbums = $state(false);
  let pending = $state(false);
  let failure = $state("");
  /** How much of the results is shown, and whether the search has any beyond that. */
  let wanted = $state.raw(FIRST);
  let hasMore = $state(false);
  let more = $state<"idle" | "loading" | "failed">("idle");
  let ended = $state(false);
  /** Aborted when the words change or the launcher closes. */
  let run = new AbortController();
  /** Whether the household's photos are still being read, so that a search can miss some. */
  let reading = $state(false);
  /** The app whose results are shown, or everything. */
  let only = $state("all");
  const appOf = (hit: Hit) => hit.type.split("/")[0] ?? hit.type;
  const moduleApp = (id: string) => apps.find((app) => app.module?.id === id);
  const appName = (id: string) =>
    moduleApp(id)?.name ?? id.charAt(0).toUpperCase() + id.slice(1);
  /**
   * The apps that returned something, in the order of their best hit. Photos that only their own
   * search found stand after the others.
   */
  const answered = $derived([
    ...new Set([...results, ...albums, ...photos].map(appOf)),
  ]);
  const filters = $derived(
    ["all", ...answered].map((value) => ({
      value,
      label: value === "all" ? t.launcher.all : appName(value),
    })),
  );

  /** A row of the list: an app, a hit, an app's full list of results, or the next results. */
  interface Option {
    key: string;
    group: string;
    /** The module the group belongs to, for its tile. */
    app?: string;
    item:
      | LauncherApp
      | Hit
      | { showAll: LauncherApp }
      | { photos: number | null }
      | { more: true };
  }
  const matches = $derived(filterApps(apps, query));
  /** One letter asks for nothing. */
  const searched = $derived(Array.from(query.trim()).length >= 2);
  const options = $derived.by((): Option[] => {
    const shown = (app: string) => only === "all" || only === app;
    const hitOption = (hit: Hit, group: string): Option => ({
      key: hit.id,
      group,
      item: hit,
    });
    return [
      ...(only === "all" ? matches : []).map((app) => ({
        key: app.id,
        group: t.common.apps,
        item: app,
      })),
      ...albums
        .filter((hit) => shown(appOf(hit)))
        .map((hit) => ({
          ...hitOption(hit, t.launcher.albums),
          app: appOf(hit),
        })),
      ...answered.filter(shown).flatMap((id) => {
        const among = results.filter((hit) => appOf(hit) === id);
        const every = id === "photos" && photos.length > 0;
        if (!among.length && !every) return [];
        const beside = every && only === "all";
        const found = every
          ? photos.slice(0, beside ? BESIDE : undefined)
          : among;
        const group = appName(id);
        const rows = found.map((hit) => ({
          ...hitOption(hit, group),
          app: id,
        }));
        // Files is the one app with a full list of results to hand the words to.
        const all = id === "files" ? moduleApp(id) : undefined;
        if (beside && (photos.length > BESIDE || morePhotos))
          return [
            ...rows,
            {
              key: `all:${id}`,
              group,
              app: id,
              item: { photos: morePhotos ? null : photos.length },
            },
          ];
        return all
          ? [
              ...rows,
              { key: `all:${id}`, group, app: id, item: { showAll: all } },
            ]
          : rows;
      }),
      ...((
        only === "photos" && photos.length > 0
          ? morePhotos || moreAlbums
          : hasMore
      )
        ? [{ key: "more", group: "", item: { more: true } as const }]
        : []),
    ];
  });
  const optionId = (index: number) => `${id}-option-${String(index)}`;
  const selected = $derived(options[active]);
  const goesOn = $derived(options.some((option) => option.key === "more"));

  const client = $derived(createApiClient<paths>(shell.api));
  const fresh = () => new Details(shell.api, shell.locale, new SvelteMap());
  let details = $state.raw(fresh());
  /** The pictures that did not load; their rows show the app's icon instead. */
  let broken = $state<readonly string[]>([]);
  const detailOf = (hit: Hit) => ({
    ...details.of(hit),
    picture: details.picture(hit),
  });

  /** Asks about a row once it is in view. */
  const inView = (hit: Hit) => (row: Element) => {
    const seen = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) details.want(hit);
    });
    seen.observe(row);
    return () => {
      seen.disconnect();
    };
  };

  /**
   * The first `want` hits that count, and those read before them, following the search's cursor.
   * `counts` is asked for once the first page is here.
   */
  async function hits(
    params: { query: string; type?: string },
    want: number,
    signal: AbortSignal,
    counts: Promise<(hit: Hit) => boolean> = Promise.resolve(() => true),
  ): Promise<{ items: Hit[]; more: boolean }> {
    const items: Hit[] = [];
    let missing = want;
    let limit = want;
    let cursor: string | null = null;
    do {
      const {
        data: page,
      }: {
        data: components["schemas"]["SearchResponse"];
      } = await client.GET("/api/v1/search", {
        params: {
          query: {
            ...params,
            limit: String(Math.min(limit, LARGEST_PAGE)),
            ...(cursor ? { cursor } : {}),
          },
        },
        signal,
        failure: t.launcher.unavailable,
      });
      cursor = page.items.length ? (page.next_cursor ?? null) : null;
      const counted = await counts;
      for (const hit of page.items) {
        // A wide page can hold more than is wanted.
        if (missing === 0 && counted(hit)) return { items, more: true };
        items.push(hit);
        if (counted(hit)) missing -= 1;
      }
      limit = page.items.every(counted) ? missing : LARGEST_PAGE;
    } while (cursor !== null && missing > 0);
    return { items, more: cursor !== null };
  }

  /**
   * Asks from the first hit each time, so that every row shown has just passed the search's
   * access check and one withdrawn since the last answer is gone.
   */
  async function ask(text: string, want: typeof FIRST, signal: AbortSignal) {
    // The groups are an addition: without them the other results still show.
    const group = (type: string, limit: number, shown: readonly Hit[]) =>
      hits({ query: text, type }, limit, signal).catch((error: unknown) => {
        // What is already shown must not stay unchecked.
        if (signal.aborted || shown.length) throw error;
        return { items: [], more: false };
      });
    const pictured = moduleApp("photos")
      ? group(PHOTO, want.photos, photos)
      : Promise.resolve({ items: [], more: false });
    const [found, named, pictures] = await Promise.all([
      // Photos with a list of their own take no other result's place.
      hits(
        { query: text },
        want.results,
        signal,
        pictured.then(
          ({ items }) =>
            (hit: Hit) =>
              items.length === 0 || hit.type !== PHOTO,
          // Said by `pictured` itself below.
          () => () => true,
        ),
      ),
      group(ALBUM, want.albums, albums),
      pictured,
    ]);
    signal.throwIfAborted();
    photos = pictures.items.filter((hit) => hit.type === PHOTO);
    morePhotos = pictures.more;
    moreAlbums = named.more;
    albums = named.items.filter((hit) => hit.type === ALBUM);
    results = found.items.filter((hit) => hit.type !== ALBUM);
    hasMore = found.more || named.more;
    wanted = want;
  }

  async function askReading(signal: AbortSignal): Promise<void> {
    if (!moduleApp("photos")) return;
    try {
      const { data } = await client.GET("/api/photos/v1/status", { signal });
      reading = data.intelligence?.semantic.reading ?? false;
    } catch {
      // The results are complete without this line.
      if (!signal.aborted) reading = false;
    }
  }

  async function search(text: string, signal: AbortSignal): Promise<void> {
    void askReading(signal);
    try {
      await ask(text, FIRST, signal);
    } catch (error) {
      if (!signal.aborted)
        failure =
          error instanceof ProblemError ? error.title : t.launcher.unavailable;
    } finally {
      if (!signal.aborted) pending = false;
    }
  }

  async function loadMore(): Promise<void> {
    if (more === "loading") return;
    const { signal } = run;
    more = "loading";
    const before = options.map((option) => option.key);
    const among = only === "photos" && photos.length > 0;
    try {
      await ask(
        query.trim(),
        {
          ...wanted,
          albums: wanted.albums + STEP,
          ...(among
            ? { photos: wanted.photos + FIRST.photos }
            : { results: wanted.results + STEP }),
        },
        signal,
      );
    } catch {
      if (!signal.aborted) more = "failed";
      return;
    }
    // The highlight stays on its row; from "More results" it goes to the first new one.
    const key = before[active];
    if (only !== "all" && !answered.includes(only)) only = "all";
    const next = options.findIndex((option) =>
      key === "more" ? !before.includes(option.key) : option.key === key,
    );
    active =
      next < 0 ? Math.max(0, Math.min(active, options.length - 1)) : next;
    more = "idle";
    ended = !goesOn;
    await tick();
    reveal();
  }

  /** Shows every photo in place of the first few, and goes on at the first new one. */
  function showPhotos(): void {
    const next = photos[BESIDE]?.id;
    only = "photos";
    active = Math.max(
      0,
      options.findIndex((option) => option.key === next),
    );
    void tick().then(reveal);
  }

  function reveal(): void {
    document
      .getElementById(optionId(active))
      ?.scrollIntoView({ block: "nearest" });
  }

  $effect(() => {
    const text = query.trim();
    results = [];
    albums = [];
    photos = [];
    morePhotos = false;
    moreAlbums = false;
    only = "all";
    failure = "";
    hasMore = false;
    more = "idle";
    ended = false;
    // What was asked about the last words is dropped; answers are kept while open.
    untrack(() => {
      details.cancel();
      details.hold(250);
    });
    const shouldSearch = open && searched;
    pending = shouldSearch;
    const controller = new AbortController();
    run = controller;
    const timer = shouldSearch
      ? setTimeout(() => {
          void search(text, controller.signal);
        }, 200)
      : undefined;
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  let chosen: Exclude<
    Option["item"],
    { more: true } | { photos: number | null }
  > | null = null;
  /** The words as they were when a full list was asked for; closing clears the field. */
  let chosenQuery = "";

  function choose(option: Option | undefined): void {
    if (!option) return;
    if ("more" in option.item) {
      void loadMore();
      return;
    }
    if ("photos" in option.item) {
      showPhotos();
      return;
    }
    chosen = option.item;
    chosenQuery = query.trim();
    open = false;
  }

  function onkeydown(event: KeyboardEvent): void {
    // Enter also confirms text an input method is composing.
    if (event.isComposing) return;
    const count = options.length;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (count)
        active = (active + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
      reveal();
    } else if (event.key === "Enter") {
      choose(selected);
    } else if (event.key === "Escape") {
      // A search field would only clear itself.
      open = false;
    } else return;
    event.preventDefault();
  }
</script>

<Dialog
  bind:open
  {fullscreen}
  variant="panel"
  title={t.common.launcher}
  onclose={() => {
    query = "";
    active = 0;
    only = "all";
    // The next search asks again: what may be seen can change.
    details.cancel();
    details = fresh();
    broken = [];
    // Opening after the dialog returned focus lets the new window take focus last.
    const item = chosen;
    chosen = null;
    if (!item) return;
    if ("deep_link" in item) {
      const { id, type, deep_link } = item;
      void shell.objects.open({ id, type, deep_link });
    } else if ("showAll" in item) {
      const module = item.showAll.module;
      if (!module) return;
      const words = new URLSearchParams({ q: chosenQuery });
      shell.windows.open(module, {
        route: `/${module.id}/search?${words.toString()}`,
      });
    } else onopen(item);
  }}
>
  <div class="ask">
    <Icon name="search" />
    <input
      class="query"
      type="search"
      role="combobox"
      aria-label={t.launcher.field}
      aria-expanded={options.length > 0}
      aria-controls="{id}-apps"
      aria-autocomplete="list"
      aria-activedescendant={selected && optionId(active)}
      autocomplete="off"
      placeholder={fullscreen ? t.common.search : t.launcher.field}
      bind:this={field}
      bind:value={query}
      oninput={() => {
        active = 0;
      }}
      {onkeydown}
    />
    {#if query}
      <IconButton
        label={t.launcher.clear}
        icon="close"
        size={fullscreen ? "lg" : "sm"}
        onclick={() => {
          query = "";
          active = 0;
          field?.focus();
        }}
      />
    {/if}
    {#if fullscreen || finger.current}
      <Button variant="quiet" onclick={() => (open = false)}>
        {t.common.close}
      </Button>
    {:else}
      <kbd>Esc</kbd>
    {/if}
  </div>
  {#if answered.length}
    <div class="filters">
      <RadioGroup
        variant="chips"
        legend={t.launcher.showFrom}
        options={filters}
        bind:value={only}
        onchange={() => {
          active = 0;
        }}
      />
    </div>
  {/if}
  <ul
    id="{id}-apps"
    class={{ touch: fullscreen }}
    role="listbox"
    aria-label={t.launcher.list}
  >
    {#each options as option, i (option.key)}
      {const item = $derived(option.item)}
      {#if option.group && option.group !== options[i - 1]?.group}
        <li role="presentation" class="section">
          {#if option.app}
            <AppTile
              app={option.app}
              icon={moduleApp(option.app)?.icon ?? "search"}
              small
            />
          {/if}
          {option.group}
        </li>
      {/if}
      <!-- The combobox keeps focus and handles the keys. -->
      {const shape = $derived("deep_link" in item ? shapeOf(item.type) : null)}
      <li
        id={optionId(i)}
        role="option"
        aria-selected={i === active}
        class={shape}
        onmousedown={(event) => {
          event.preventDefault();
          choose(option);
        }}
        {@attach "deep_link" in item ? inView(item) : undefined}
      >
        {#if "more" in item}
          <span class="all">
            {more === "failed" ? t.launcher.moreAgain : t.launcher.more}
          </span>
        {:else if "photos" in item}
          <span class="all">{t.launcher.showEvery(item.photos)}</span>
        {:else if "showAll" in item}
          <span class="all">{t.launcher.showAll(item.showAll.name)}</span>
        {:else if "deep_link" in item}
          {const detail = $derived(detailOf(item))}
          {const text = $derived(item.snippet.replaceAll(/<\/?b>/g, ""))}
          <!-- A list has no text of its own: the search sends the German name of a
               first list that nobody renamed, and nothing for any other. -->
          {const list = $derived(item.type === "tasks/list")}
          {const title = $derived(
            list && t.launcher.firstLists[item.title] === text
              ? text
              : item.line?.untitled
                ? t.launcher.untitled
                : titleOf(item),
          )}
          {const found = $derived(list ? "" : text)}
          {const icon = $derived(
            ICON_NAMES.find((name) => name === item.icon) ?? "search",
          )}
          {#if shape === "tile" || shape === "card"}
            <span class="picture">
              {#if detail.picture && !broken.includes(item.id)}
                <!-- The title beside it names the row. -->
                <img
                  src={detail.picture}
                  alt=""
                  loading="lazy"
                  onerror={() => {
                    broken = [...broken, item.id];
                  }}
                />
              {:else}
                <Icon name={icon} size="lg" />
              {/if}
            </span>
          {:else}
            <Icon name={icon} />
          {/if}
          <span class="hit">
            <span class={{ "visually-hidden": shape === "tile" }}>
              {title}
              {#if isNote(item)}<span class="snippet">
                  {t.launcher.note}
                </span>{/if}
            </span>
            {#if shape === "tile"}
              <span class="snippet">{detail.line ?? ""}</span>
            {:else if shape === "card"}
              <span class="snippet">
                {detail.line ?? (item.type === ALBUM ? t.launcher.album : "")}
              </span>
            {:else if detail.line}
              {const [above, last] = $derived(splitPath(detail.line))}
              <span class="snippet line">
                {#if above}<span class="above">{above}</span><span class="mark">
                    {MARK}
                  </span>{/if}<span class="last">{last}</span>{#if found}<span
                    class="found"
                  >
                    {` · ${found}`}
                  </span>{/if}
              </span>
            {:else if found}
              <span class="snippet">{found}</span>
            {/if}
          </span>
          {#if detail.length}
            <span class="length">{detail.length}</span>
          {/if}
        {:else}
          <AppTile app={item.module?.id ?? item.id} icon={item.icon} small />
          {item.name}
        {/if}
      </li>
    {/each}
  </ul>
  <div role="status">
    {#if pending}
      <Spinner size="sm" label={t.launcher.searching} />
    {:else if more === "loading"}
      <p class="empty">{t.launcher.loadingMore}</p>
    {:else if more === "failed"}
      <p class="empty">{t.launcher.moreFailed}</p>
    {:else if failure}
      <p class="empty">{failure}</p>
    {:else if !options.length}
      <p class="empty">{t.launcher.noMatch(query.trim())}</p>
    {:else if ended && !goesOn}
      <p class="empty">{t.launcher.end}</p>
    {/if}
    {#if reading && searched && !pending && !failure && (only === "all" || only === "photos")}
      <p class="empty">{t.launcher.photosReading}</p>
    {/if}
  </div>
  {#if !fullscreen}
    <p class="keys">
      <span><kbd>↑</kbd> <kbd>↓</kbd> {t.launcher.toMove}</span>
      <span><kbd>Enter</kbd> {t.launcher.toOpen}</span>
      <span><kbd>Esc</kbd> {t.launcher.toClose}</span>
    </p>
  {/if}
</Dialog>

<style>
  .ask {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-block-end: 1px solid var(--line);
    color: var(--ink-muted);
  }

  .ask:focus-within {
    border-color: var(--accent);
  }

  .query {
    flex: 1;
    min-inline-size: 0;
    block-size: var(--control-lg);
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--ink);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }

  /* The browser's own clear mark is replaced by ours, in the text's colour. */
  .query::-webkit-search-cancel-button {
    display: none;
  }

  kbd {
    padding: 0 var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-xs);
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .filters {
    padding: var(--space-3) var(--space-4) 0;
  }

  [role="status"] {
    padding-inline: var(--space-4);
  }

  .keys {
    position: sticky;
    inset-block-end: 0;
    background: var(--surface-raised);
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-block-start: 1px solid var(--line);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }

  /* On a phone held sideways they would lie over the field, with the keyboard below it. */
  @media (pointer: coarse) and (max-height: 400px) {
    .keys {
      display: none;
    }
  }

  .section {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin: var(--space-3) 0 var(--space-1);
    padding-inline: var(--space-3);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }

  ul {
    display: grid;
    /* Four tiles beside each other in the panel, two on a phone. */
    grid-template-columns: repeat(
      auto-fill,
      minmax(calc(var(--space-16) * 2 + var(--space-3)), 1fr)
    );
    column-gap: var(--space-2);
    margin: 0;
    padding: 0 var(--space-2) var(--space-2);
    list-style: none;
  }

  /* Each row takes the width; pictures and covers stand beside each other. */
  li {
    box-sizing: border-box;
    grid-column: 1 / -1;
    min-inline-size: 0;
  }

  [role="option"].tile,
  [role="option"].card {
    grid-column: auto;
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
    padding: var(--space-2);
  }

  .picture {
    display: grid;
    place-items: center;
    overflow: hidden;
    aspect-ratio: 1;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    color: var(--ink-muted);
  }

  .picture img {
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }

  .hit .snippet {
    min-block-size: 1lh;
  }

  /* The words found give way first, then the folders above; the last folder stays. */
  .hit .line {
    display: flex;
  }

  .hit .line span {
    white-space: pre;
  }

  .line .above {
    flex: 0 1 auto;
    min-inline-size: 0;
  }

  .line .mark {
    flex: none;
  }

  .line .last {
    flex: none;
    max-inline-size: 100%;
  }

  .line .found {
    /* Only what the path leaves: a folder loses nothing to these words. */
    flex: 1 1 0;
    min-inline-size: 0;
  }

  /* Covers beside each other share their rows, so the lines under the names stay level. */
  [role="option"].card {
    display: grid;
    grid-template-rows: subgrid;
    grid-row: span 3;
    row-gap: var(--space-1);
  }

  .card .picture {
    margin-block-end: var(--space-1);
  }

  .card .hit {
    display: contents;
  }

  /* A cover's name gets a second line before it is cut. */
  .card .hit span:first-child {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  .all {
    color: var(--accent-ink);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }

  .hit {
    font: var(--type-body-strong);
    display: grid;
    min-inline-size: 0;
    gap: var(--space-1);
  }

  .length {
    flex: none;
    margin-inline-start: auto;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    font-variant-numeric: tabular-nums;
  }

  .hit span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .snippet {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }

  [role="option"] {
    /* Arrow keys must not scroll a row under the key hints. */
    scroll-margin-block-end: var(--space-12);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    cursor: pointer;
  }

  .touch [role="option"] {
    min-block-size: var(--touch-target);
  }

  [role="option"]:hover {
    background: var(--surface-hover);
  }

  [aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .empty {
    margin: var(--space-2) 0 0;
    color: var(--ink-muted);
  }

  /* A picture is marked by a ring around it; a filled block would swallow it. */
  [role="option"].tile[aria-selected="true"],
  [role="option"].card[aria-selected="true"] {
    background: transparent;
  }

  [aria-selected="true"] .picture {
    box-shadow: var(--focus-ring);
  }
</style>
