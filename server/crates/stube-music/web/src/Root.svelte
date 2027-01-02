<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import {
    isGlobalId,
    matchRoute,
    ProblemError,
    type ModuleContext,
    type Route,
  } from "@stube/sdk";
  import { createApiClient } from "@stube/sdk/client";
  import type { components, paths } from "@stube/sdk/openapi";
  import {
    Button,
    Cover,
    CoverGrid,
    IconButton,
    inPageLanguage,
    itemMenu,
    Menu,
    provideUiTexts,
    TextField,
    EmptyState,
    SectionNav,
    Spinner,
    ProblemView,
    type MenuItem,
    type Point,
    type UiTexts,
  } from "@stube/ui";
  import Mounted from "./Mounted.svelte";
  import Player from "./Player.svelte";
  import { artworkUrl } from "./artwork.ts";
  import {
    clock,
    lasting,
    type Now,
    type Playable,
    type PlayerHandle,
  } from "./player.ts";
  import { texts } from "./texts/index.ts";

  let { ctx, uiTexts }: { ctx: ModuleContext; uiTexts?: UiTexts | undefined } =
    $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
  const t = texts();
  const views = ["albums", "artists", "tracks"] as const;
  const sections = [
    { id: "albums", label: t.views.albums, icon: "grid" },
    { id: "artists", label: t.views.artists, icon: "people" },
    { id: "tracks", label: t.views.tracks, icon: "music" },
  ] as const;
  type Schemas = components["schemas"];
  /** What a row, a page or the menu shows of a track, an album or an artist. */
  type Entry = { id: string } & Partial<
    Pick<
      Schemas["TrackDetail"],
      "title" | "artists" | "album" | "file_name" | "year"
    > &
      Pick<Schemas["AlbumSummary"], "artwork"> &
      Pick<
        Schemas["ArtistDetail"],
        "name" | "albums" | "appears_on" | "track_count"
      > &
      Pick<Schemas["AlbumDetail"], "discs"> &
      Pick<Schemas["AlbumTrack"], "duration_ms" | "track_number">
  >;
  const client = $derived(createApiClient<paths>(ctx.api));
  let collection = $state("albums");
  let id = $state("");
  let file = $state("");
  let query = $state("");
  let draft = $state("");
  /** They opened the search, and have not looked for anything yet. */
  let finding = $state(false);
  let rows = $state<Entry[]>([]);
  let detail = $state<Entry>();
  let cursor = $state<string>();
  let problem = $state<ProblemError>();
  let loading = $state(false);
  /** The next page did not come. It waits for a click then, so that it is not asked for again and again. */
  let stalled = $state(false);
  let generation = 0;
  /** The generation of the refresh that waits for its answer. */
  let refreshing = 0;
  let player: PlayerHandle;
  let now = $state.raw<Now>();
  const searching = $derived(
    collection === "tracks" && !id && !file && (finding || query !== ""),
  );
  const albumTracks = $derived<Entry[]>(
    detail?.discs?.flatMap((disc) => disc.tracks) ?? [],
  );
  /** Of the longest number. A list of songs from many albums has none, and so no gap for them. */
  const digits = $derived(
    Math.max(0, ...albumTracks.map((t) => String(t.track_number ?? "").length)),
  );

  /** Counts what they chose to hear. An album that answers after a later choice stays silent. */
  let choice = 0;
  function play(tracks: Entry[], start = 0, from = detail) {
    choice++;
    player.play(
      tracks.map((track) => ({
        id: track.id,
        title: track.title ?? "",
        artists: names(track.artists),
        album: track.album?.title ?? (from?.discs ? from.title : "") ?? "",
        albumId: track.album?.id ?? (from?.discs ? from.id : undefined),
        artwork: track.album?.artwork ?? from?.artwork ?? null,
      })),
      start,
    );
  }

  const tracks = (count?: number) =>
    count === undefined ? "" : t.tracks(count);

  const name = $derived(detail?.title ?? detail?.name);
  $effect(() => {
    ctx.window.setTitle(name ? `${t.app} · ${name}` : t.app);
  });

  const names = (artists: Entry["artists"]) =>
    artists?.map((artist) => artist.name).join(", ") ?? "";
  /** Who is on every song of the album, or that it is by many. */
  const by = $derived.by(() => {
    const [first, ...others] = albumTracks.flatMap(({ artists }) =>
      artists?.length ? [artists] : [],
    );
    const everywhere = first?.filter((artist) =>
      others.every((artists) => artists.some(({ id }) => id === artist.id)),
    );
    return everywhere?.length === 0 ? t.various : names(everywhere);
  });
  /** Under the name of an album: who made it, and what it is like. */
  const about = $derived.by(() => {
    if (!detail?.discs) return [detail?.year];
    return [
      by,
      [
        detail.year,
        tracks(detail.track_count),
        detail.duration_ms && lasting(detail.duration_ms, ctx.session.locale),
      ]
        .filter(Boolean)
        .join(" · "),
    ];
  });

  /** The list they came from, and what they opened one after another from there. */
  let trail: string[] = [];
  /** The song to bring into view once its album is on screen. */
  let sought = $state.raw<{ albumId: string; song: string }>();
  $effect(() => {
    const wanted = sought;
    if (wanted?.albumId !== id || loading) return;
    const row = `.track[data-item="${CSS.escape(wanted.song)}"]`;
    sought = undefined;
    // A window that was away has no size before the next frame.
    requestAnimationFrame(() => {
      view.querySelector(row)?.scrollIntoView({ block: "nearest" });
    });
  });
  function goBack() {
    ctx.navigate(trail.at(-2) ?? "/" + collection);
  }

  const searchId = $props.id();
  /** The songs are what can be searched, so from elsewhere it leads to them. */
  function search() {
    finding = true;
    if (collection !== "tracks" || id || file) ctx.navigate("/tracks");
  }
  function endSearch() {
    finding = false;
    if (query) ctx.navigate("/tracks");
    document.getElementById(searchId)?.focus();
  }
  const searchForm = (form: HTMLElement) => {
    form.addEventListener("keydown", (event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      endSearch();
    });
    untrack(() => {
      if (finding) form.querySelector("input")?.focus();
    });
  };

  function open(item: Entry) {
    ctx.navigate("/" + (item.id.split(":")[2] ?? "") + "/" + item.id);
  }

  /** From a list, where the tracks of the album are not known yet. */
  async function playAlbum(album: Entry) {
    const mine = ++choice;
    try {
      const { data } = await client.GET("/api/music/v1/albums/{id}", {
        params: { path: { id: album.id } },
        signal: ctx.signal,
      });
      if (mine === choice)
        play(
          data.discs.flatMap((disc) => disc.tracks),
          0,
          data,
        );
    } catch (error) {
      if (ctx.signal.aborted || mine !== choice) return;
      const gone =
        error instanceof ProblemError && [403, 404].includes(error.status);
      ctx.toast(gone ? t.albumGone : t.albumFailed, { kind: "error" });
    }
  }

  /** The track, album or artist whose menu is open, and where. */
  let asked = $state.raw<{ item: Entry; at: Point }>();
  const menuId = searchId;
  /** The tracks that play after one another from here. */
  const trackList = $derived(detail ? albumTracks : rows);
  const shown = $derived([
    ...rows,
    ...(detail?.artists ?? []),
    ...(detail?.album ? [detail.album] : []),
    ...(detail?.albums ?? []),
    ...(detail?.appears_on ?? []),
    ...albumTracks,
  ]);
  const menuItems = $derived.by((): MenuItem[] => {
    const item = asked?.item;
    if (!item) return [];
    const kind = item.id.split(":")[2];
    return [
      ...(kind === "track"
        ? [
            {
              id: "play",
              label: t.play,
              onselect: () => {
                play(
                  trackList,
                  trackList.findIndex(({ id }) => id === item.id),
                );
              },
            },
          ]
        : []),
      ...(kind === "album"
        ? [
            {
              id: "play",
              label: t.playAlbum,
              onselect: () => void playAlbum(item),
            },
          ]
        : []),
      {
        id: "open",
        label: t.open,
        hint: "Enter",
        onselect: () => {
          open(item);
        },
      },
    ];
  });

  /** The track, album or artist `id`. */
  async function one(): Promise<Entry> {
    const options = { params: { path: { id } }, signal: ctx.signal };
    if (collection === "tracks")
      return (await client.GET("/api/music/v1/tracks/{id}", options)).data;
    if (collection === "artists")
      return (await client.GET("/api/music/v1/artists/{id}", options)).data;
    return (await client.GET("/api/music/v1/albums/{id}", options)).data;
  }

  /** A page of the list they look at. */
  async function page(from: { cursor?: string; limit?: number }): Promise<{
    items: Entry[];
    next_cursor?: string | null;
  }> {
    const { signal } = ctx;
    if (collection === "tracks") {
      const search = {
        ...(file ? { file } : {}),
        ...(query ? { q: query } : {}),
      };
      const params = { query: { ...search, ...from } };
      return (await client.GET("/api/music/v1/tracks", { params, signal }))
        .data;
    }
    const params = { query: from };
    if (collection === "artists")
      return (await client.GET("/api/music/v1/artists", { params, signal }))
        .data;
    return (await client.GET("/api/music/v1/albums", { params, signal })).data;
  }

  /** A list as they left it, and what they opened from it. */
  interface Place {
    query: string;
    rows: Entry[];
    cursor: string | undefined;
    top: number;
    opened: string;
  }
  let view: HTMLElement;
  let whole = $state<HTMLElement>();
  let width = $state(0);
  /** Only a few words fit on a line: the bar scrolls with the page then, or the list had no room. */
  const cramped = $derived(
    whole !== undefined &&
      width > 0 &&
      width < 14 * parseFloat(getComputedStyle(whole).fontSize),
  );
  /** The last place in each list, so that going back does not start at the top. */
  let places: Record<string, Place> = {};

  function leave(opened: string) {
    if (id || file || !rows.length) return;
    places[collection] = { query, rows, cursor, top: view.scrollTop, opened };
  }

  /** Shows the list where they left it, and asks the server whether it still holds. */
  async function comeBack(place: Place) {
    const current = ++generation;
    problem = undefined;
    stalled = false;
    loading = false;
    detail = undefined;
    rows = place.rows;
    cursor = place.cursor;
    await tick();
    if (current !== generation) return;
    view.scrollTop = place.top;
    if (place.opened) {
      const item = view.querySelector<HTMLElement>(
        `button[data-item="${CSS.escape(place.opened)}"]`,
      );
      // The window may have another size by now.
      item?.scrollIntoView({ block: "nearest" });
      if (document.activeElement === document.body)
        item?.focus({ preventScroll: true });
    }
    await refresh();
  }

  const refusal = (error: unknown) =>
    error instanceof ProblemError && [401, 403, 404].includes(error.status);

  async function load() {
    const current = ++generation;
    problem = undefined;
    stalled = false;
    rows = [];
    detail = undefined;
    cursor = undefined;
    loading = collection !== "";
    if (!loading) return;
    try {
      if (id) {
        const found = await one();
        if (current === generation) detail = found;
        return;
      }
      const { items, next_cursor } = await page({});
      if (current !== generation) return;
      if (file && items[0]) {
        ctx.navigate("/track/" + items[0].id, { replace: true });
        return;
      }
      rows = items;
      cursor = next_cursor ?? undefined;
    } catch (error) {
      if (current === generation) fail(error);
    } finally {
      if (current === generation) loading = false;
    }
  }

  /** Says where to go from a track, an album or an artist that is gone, unless the server does. */
  function withWayOn(refused: ProblemError): ProblemError {
    const { status, detail, title, type } = refused;
    if (!id || detail || ![403, 404].includes(status)) return refused;
    return new ProblemError(
      { type, title, status, detail: t.chooseView },
      new Response(null, { status }),
    );
  }

  function fail(error: unknown) {
    // Without access to one list, theirs to the others may have ended too.
    const status = error instanceof ProblemError ? error.status : 0;
    if (!id || status === 401 || status === 403) places = {};
    rows = [];
    cursor = undefined;
    detail = undefined;
    problem =
      error instanceof ProblemError
        ? withWayOn(inPageLanguage(error))
        : new ProblemError(
            { type: "urn:stube:problem:internal", title: t.loadFailed },
            new Response(null, { status: 500 }),
          );
  }

  async function more() {
    if (loading || !cursor) return;
    const current = ++generation;
    loading = true;
    stalled = false;
    try {
      const { items, next_cursor } = await page({ cursor });
      if (current !== generation) return;
      rows = [...rows, ...items];
      cursor = next_cursor ?? undefined;
    } catch (error) {
      if (current !== generation) return;
      if (refusal(error)) fail(error);
      else stalled = true;
    } finally {
      if (current === generation) loading = false;
    }
  }

  /**
   * Reads again what is on screen, and as much of it. It stays until the answer, so that nobody
   * loses their place, and goes only when the server refuses it.
   */
  async function refresh() {
    if (loading || !collection) return;
    if (problem || file || (id && !detail)) return load();
    const current = (refreshing = ++generation);
    try {
      if (id) {
        const found = await one();
        if (current === generation) detail = found;
        return;
      }
      const again: Entry[] = [];
      let next: string | undefined;
      do {
        const answer = await page({
          ...(next ? { cursor: next } : {}),
          ...(rows.length > 50 ? { limit: 200 } : {}),
        });
        if (current !== generation) return;
        again.push(...answer.items);
        next = answer.next_cursor ?? undefined;
      } while (next && again.length < rows.length);
      rows = again;
      cursor = next;
    } catch (error) {
      if (current === generation && refusal(error)) fail(error);
    } finally {
      if (refreshing === current) refreshing = 0;
    }
  }

  /** Asks for the next page a little before somebody reaches the end of this one. */
  function near(button: HTMLElement) {
    const observer = new IntersectionObserver(
      (seen) => {
        // A busy browser reports several changes at once; the last one holds.
        if (seen.at(-1)?.isIntersecting && !stalled) void more();
      },
      { root: button.closest(".view"), rootMargin: "600px" },
    );
    observer.observe(button);
    return () => {
      observer.disconnect();
    };
  }

  function show(route: Route) {
    const match = matchRoute(
      ["/album/{id}", "/artist/{id}", "/track/{id}", "/play/file/{id}"],
      route.path,
    );
    const candidate = match?.params["id"];
    leave(candidate ?? "");
    const kind = match?.pattern.split("/")[1] ?? "";
    const here =
      route.path + (route.query.size ? "?" + route.query.toString() : "");
    if (!candidate) trail = [here];
    // Only an address that leads on to the track.
    else if (kind === "play") trail = [];
    else if (trail.at(-2) === here) trail.pop();
    else if (trail.at(-1) !== here) trail.push(here);
    file =
      candidate &&
      kind === "play" &&
      isGlobalId(candidate) &&
      candidate.startsWith("stube:files:file:")
        ? candidate
        : "";
    id =
      kind !== "play" &&
      candidate &&
      isGlobalId(candidate) &&
      candidate.startsWith("stube:music:" + kind + ":")
        ? candidate
        : "";
    collection = id
      ? kind + "s"
      : file
        ? "tracks"
        : route.path === "/"
          ? "albums"
          : ["/albums", "/artists", "/tracks"].includes(route.path)
            ? route.path.slice(1)
            : "";
    query =
      !file && !id && collection === "tracks"
        ? (route.query.get("q") ?? "")
        : "";
    draft = query;
    if (collection !== "tracks" || id || file) finding = false;
    const place = id || file ? undefined : places[collection];
    if (place?.query === query) void comeBack(place);
    else {
      view.scrollTop = 0;
      void load();
    }
  }
  onMount(() => {
    const off = ctx.onRouteChange(show);
    show(ctx.route);
    function back() {
      void refresh();
      void player.check();
    }
    const unfocus = ctx.window.onStateChange((state) => {
      if (state.focused) back();
    });
    window.addEventListener("focus", back);
    // Covers and songs also arrive while somebody only looks.
    const timer = setInterval(() => {
      if (problem || document.hidden || ctx.window.state === "minimized")
        return;
      // Asking again would drop an answer that is slow to come.
      if (refreshing !== generation) void refresh();
    }, 60_000);
    return () => {
      generation++;
      clearInterval(timer);
      off();
      unfocus();
      window.removeEventListener("focus", back);
    };
  });
</script>

{#snippet albums(items: Entry[])}
  <CoverGrid
    icon="music"
    keyAttribute="data-item"
    items={items.map((album) => ({
      key: album.id,
      title: album.title ?? "",
      caption: album.year ? String(album.year) : tracks(album.track_count),
      cover: artworkUrl(ctx.api, album.artwork, 300),
    }))}
    onopen={(key: string) => {
      const album = items.find((item) => item.id === key);
      if (album) open(album);
    }}
  />
{/snippet}

{#snippet entry(item: Entry, current = false)}
  {const artwork = $derived(item.album ? item.album.artwork : item.artwork)}
  <Button
    class="music-item"
    variant="quiet"
    data-item={item.id}
    aria-current={current ? "true" : undefined}
    onclick={() => {
      open(item);
    }}
  >
    {#if artwork !== undefined}
      <span class="small">
        <Cover
          src={artworkUrl(ctx.api, artwork, 128)}
          icon="music"
          shape={item.id.split(":")[2] === "artist" ? "round" : "square"}
        />
      </span>
    {/if}
    <span class="row">
      <span class="title">{item.title ?? item.name}</span>
      {#if item.artists?.length}<span
          class={{ same: names(item.artists) === by }}
        >
          {names(item.artists)}
        </span>
      {:else if item.year}<span>{item.year}</span>
      {:else if item.track_count !== undefined}<span>
          {tracks(item.track_count)}
        </span>{/if}
    </span>
  </Button>
{/snippet}

{#snippet playable(item: Entry, list: Entry[])}
  {const held = $derived(now?.id === item.id)}
  {const sounds = $derived(held && !now?.paused)}
  <div class={["track", { held }]} data-item={item.id}>
    {#if digits}
      <span class="number" style:--digits={digits}>
        {item.track_number ?? ""}
      </span>
    {/if}
    <IconButton
      label={sounds ? t.pauseOne(item.title) : t.playOne(item.title)}
      icon={sounds ? "pause" : "play"}
      onclick={() => {
        if (held) player.toggle();
        else play(list, list.indexOf(item));
      }}
    />
    {@render entry(item, held)}
    {#if item.duration_ms}
      <span class="length">{clock(item.duration_ms / 1000)}</span>
    {/if}
  </div>
{/snippet}

{#snippet nav(variant: "side" | "bar")}
  <SectionNav
    label={t.views.label}
    {sections}
    {variant}
    current={collection}
    onselect={(view: string) => {
      ctx.navigate("/" + view);
    }}
  />
{/snippet}

{#snippet bar()}
  <header class={{ opened: id || file }}>
    {#if id || file}
      <IconButton label={t.back} icon="chevron-left" onclick={goBack} />
    {:else}
      <div class="switch">{@render nav("bar")}</div>
    {/if}
    <h1>
      {sections.find((view) => view.id === collection)?.label ?? t.app}
    </h1>
    <IconButton
      id={searchId}
      label={searching ? t.endSearch : t.search}
      icon={searching ? "close" : "search"}
      onclick={searching ? endSearch : search}
    />
  </header>
  {#if searching}
    <form
      {@attach searchForm}
      onsubmit={(event) => {
        event.preventDefault();
        ctx.navigate(
          "/tracks" +
            (draft.trim()
              ? "?" + new URLSearchParams({ q: draft.trim() }).toString()
              : ""),
        );
      }}
    >
      <TextField type="search" label={t.title} bind:value={draft} />
      <Button type="submit">{t.find}</Button>
    </form>
  {/if}
{/snippet}

<section
  class="music"
  aria-label={t.library}
  bind:this={whole}
  bind:clientWidth={width}
>
  <div class="frame">
    <div class="side">{@render nav("side")}</div>
    <div class="main">
      {#if !cramped}{@render bar()}{/if}
      <div
        class="view"
        bind:this={view}
        {@attach itemMenu({
          items: "[data-item]",
          ask: (element, at) => {
            const id = element.getAttribute("data-item");
            const item = shown.find((entry) => entry.id === id);
            if (item) asked = { item, at };
            return item !== undefined;
          },
        })}
      >
        {#if cramped}{@render bar()}{/if}
        {#if collection && !id && !file}<Mounted {ctx} />{/if}
        {#if problem}
          <ProblemView {problem} onretry={() => void load()} />
        {:else if !collection || (file && !loading)}
          <EmptyState
            icon="music"
            title={file ? t.noTrack : t.noPage}
            description={t.chooseView}
          />
        {:else if detail}
          <div class="head">
            {#if detail.discs}
              <div class="large">
                <Cover
                  src={artworkUrl(ctx.api, detail.artwork, 600)}
                  icon="music"
                />
              </div>
            {/if}
            <div class="about">
              <h2>{detail.title ?? detail.name}</h2>
              {#each about.filter(Boolean) as line (line)}<p>{line}</p>{/each}
              <div>
                {#if albumTracks.length}
                  <Button
                    variant="primary"
                    onclick={() => {
                      play(albumTracks);
                    }}
                  >
                    {t.playAlbum}
                  </Button>
                {:else if detail.file_name}
                  <Button
                    variant="primary"
                    onclick={() => {
                      if (detail) play([detail]);
                    }}
                  >
                    {t.play}
                  </Button>
                {/if}
              </div>
            </div>
          </div>
          {#if (detail.artists?.length ?? 0) > 0 || detail.album}
            <div class="rows">
              {#each detail.artists ?? [] as artist, position (position)}
                {@render entry(artist)}
              {/each}
              {#if detail.album}{@render entry(detail.album)}{/if}
            </div>
          {/if}
          {#if detail.file_name}<p>{detail.file_name}</p>{/if}
          {#if detail.albums?.length}{@render albums(detail.albums)}{/if}
          {#if detail.appears_on?.length}
            <h3>{t.appearsOn}</h3>
            {@render albums(detail.appears_on)}
          {/if}
          {#each detail.discs ?? [] as disc (disc.number)}
            {#if (detail.discs?.length ?? 0) > 1}<h3>
                {t.disc(disc.number)}
              </h3>{/if}
            <div class="rows">
              {#each disc.tracks as track (track.id)}
                {@render playable(track, albumTracks)}
              {/each}
            </div>
          {/each}
        {:else}
          {#if collection === "albums"}
            {#if rows.length}{@render albums(rows)}{/if}
          {:else if rows.length}
            <div class="rows">
              {#each rows as row (row.id)}
                {#if collection === "tracks"}{@render playable(row, rows)}
                {:else}{@render entry(row)}{/if}
              {/each}
            </div>
          {/if}
          {#if loading}<Spinner label={t.loading} />
          {:else if cursor}
            {#if stalled}<p role="alert">{t.moreFailed}</p>{/if}
            {#key cursor}
              <!-- A new one for each page: an observer says nothing while its button stays in sight. -->
              <div {@attach near}>
                <Button onclick={() => void more()}>{t.more}</Button>
              </div>
            {/key}
          {:else if !rows.length}
            <EmptyState
              icon="music"
              title={query
                ? t.empty.noMatch
                : t.empty[
                    views.find((view) => view === collection) ?? "albums"
                  ]}
              description={query ? t.empty.tryOther : t.empty.add}
            />
          {/if}
        {/if}
      </div>
    </div>
  </div>
  <Menu
    id="{menuId}-item"
    label={t.actions(asked?.item.title ?? asked?.item.name ?? "")}
    items={menuItems}
    at={asked?.at ?? null}
    ontoggle={(opened: boolean) => {
      if (!opened) asked = undefined;
    }}
  />
  <Player
    bind:this={player}
    {ctx}
    onnow={(next?: Now) => (now = next)}
    onshow={({ id: song, albumId }: Playable) => {
      const opened = albumId ?? song;
      if (id !== opened)
        ctx.navigate((albumId ? "/album/" : "/track/") + opened);
      sought = albumId ? { albumId, song } : undefined;
    }}
  />
</section>

<style>
  .music {
    container: music / inline-size;
    box-sizing: border-box;
    height: 100%;
    display: flex;
    flex-direction: column;
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
  .frame {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  /* The sidebar of a wide window; a narrow one has the switch where the name would be. */
  .side {
    display: none;
    flex: none;
    inline-size: 13rem;
  }
  .side > :global(nav) {
    flex: 1;
  }
  .main {
    container-type: inline-size;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  header {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
    border-block-end: 1px solid var(--line);
  }
  .view > header {
    margin: calc(-1 * var(--space-3)) calc(-1 * var(--space-3)) 0;
  }
  .switch {
    min-width: 0;
  }
  h1 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  @container music not ((min-width: 560px) and (min-width: 35rem)) {
    header:not(.opened) h1 {
      position: absolute;
      inline-size: 1px;
      block-size: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  @container music (min-width: 560px) and (min-width: 35rem) {
    .side {
      display: flex;
    }
    .switch {
      display: none;
    }
    header {
      min-block-size: calc(var(--space-12) + var(--space-2));
      box-sizing: border-box;
      padding: var(--space-2) var(--space-6);
    }
  }
  .view {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
  }
  /* The margins of the albums in Photos. */
  @container (min-width: 560px) and (min-width: 35rem) {
    .view {
      padding: var(--space-4) var(--space-6);
    }
  }
  .view > :global(*) {
    flex: none;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
  }
  .about {
    /* Beside the cover where there is room, else below it, however long the title is. */
    flex: 1 1 10em;
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    min-width: 0;
  }
  .large {
    inline-size: calc(var(--space-16) * 3.5);
    max-inline-size: 100%;
  }
  @container (min-width: 560px) and (min-width: 35rem) {
    .head {
      margin-block-end: var(--space-2);
    }
  }
  /* A phone keeps the title and the first tracks in sight. */
  @container (max-width: 30rem) {
    .head {
      gap: var(--space-3);
    }
    .large {
      inline-size: calc(var(--space-16) * 1.75);
    }
  }
  /* Rows reach into the margin, so that their words start where the headings do. */
  .rows {
    display: flex;
    flex-direction: column;
    margin-inline: calc(-1 * var(--space-2));
  }
  .small {
    flex: none;
    inline-size: var(--space-10);
  }
  .track {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline: var(--space-2);
  }
  .number,
  .length {
    flex: none;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    font-variant-numeric: tabular-nums;
    text-align: end;
  }
  .number {
    min-inline-size: calc(var(--digits) * (1ch + var(--type-meta-tracking)));
  }
  /* A bar and a fill, so that colour is not the only sign. */
  .held {
    border-radius: var(--radius-sm);
    background: var(--accent-soft);
    box-shadow: inset var(--space-1) 0 0 var(--accent);
  }
  .track > :global(button.music-item) {
    flex: 1;
    min-width: 0;
  }
  .view :global(button.music-item) {
    justify-content: start;
    gap: var(--space-3);
    min-height: var(--control-lg);
    height: auto;
    /* With its border, as wide as the rows reach into the margin. */
    padding: var(--space-1) calc(var(--space-2) - 1px);
    text-align: start;
  }
  form {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-1);
    align-items: end;
    padding: var(--space-2) var(--space-3) 0;
  }
  .view > form {
    padding: 0;
  }
  @container music (min-width: 560px) and (min-width: 35rem) {
    form {
      padding: var(--space-3) var(--space-6) 0;
    }
  }
  form > :global(:first-child) {
    /* Too narrow for the button beside it, the field takes the line. */
    flex: 1 1 min(100%, 12em);
    min-width: 0;
  }
  .row {
    display: grid;
    flex: 1;
    text-align: start;
    font: var(--type-meta);
  }
  .title {
    color: var(--ink);
    font: var(--type-body);
  }
  /* The top of the album's page has said it already. */
  @container not ((min-width: 560px) and (min-width: 35rem)) {
    .same {
      display: none;
    }
  }
  /* As in the list of Files: one line, with the artist in a column of its own. */
  @container (min-width: 560px) and (min-width: 35rem) {
    .row {
      grid-template-columns: minmax(0, 3fr) minmax(0, 2fr);
      column-gap: var(--space-4);
      align-items: baseline;
    }
    .small {
      inline-size: var(--space-8);
    }
    .view :global(button.music-item) {
      min-height: var(--control-md);
      padding-block: 0;
    }
  }
  @media (pointer: coarse) {
    .view :global(button.music-item) {
      min-height: var(--touch-target);
    }
  }
  span {
    color: var(--ink-muted);
    min-width: 0;
  }
  p,
  h2,
  h3 {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  .about > p {
    color: var(--ink-muted);
  }
  .about > div {
    margin-block-start: var(--space-1);
  }
  /* Only a few words fit on a line: the text is large for the window. */
  @container (max-width: 14em) {
    .view {
      hyphens: auto;
    }
    /* The words need the width of a row more than its picture does. */
    .small {
      display: none;
    }
  }
</style>
