<script lang="ts">
  import { onMount } from "svelte";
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
    IconButton,
    itemMenu,
    Menu,
    TextField,
    EmptyState,
    Spinner,
    ProblemView,
    type MenuItem,
    type Point,
  } from "@stube/ui";
  import Mounted from "./Mounted.svelte";
  import Player from "./Player.svelte";
  import type { PlayerHandle } from "./player.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
  const views = ["Albums", "Artists", "Tracks"];
  type Schemas = components["schemas"];
  /** What a row, a page or the menu shows of a track, an album or an artist. */
  type Entry = { id: string } & Partial<
    Pick<
      Schemas["TrackDetail"],
      "title" | "artists" | "album" | "file_name" | "year"
    > &
      Pick<
        Schemas["ArtistDetail"],
        "name" | "albums" | "appears_on" | "track_count"
      > &
      Pick<Schemas["AlbumDetail"], "discs">
  >;
  const client = $derived(createApiClient<paths>(ctx.api));
  let collection = $state("albums");
  let id = $state("");
  let file = $state("");
  let query = $state("");
  let draft = $state("");
  let rows = $state<Entry[]>([]);
  let detail = $state<Entry>();
  let cursor = $state<string>();
  let problem = $state<ProblemError>();
  let loading = $state(false);
  let generation = 0;
  let player: PlayerHandle;
  const albumTracks = $derived<Entry[]>(
    detail?.discs?.flatMap((disc) => disc.tracks) ?? [],
  );

  /** Counts what they chose to hear. An album that answers after a later choice stays silent. */
  let choice = 0;
  function play(tracks: Entry[], start = 0) {
    choice++;
    player.play(
      tracks.map((track) => ({
        id: track.id,
        title: track.title ?? "",
        artists: track.artists?.map((a) => a.name).join(", ") ?? "",
      })),
      start,
    );
  }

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
      if (mine === choice) play(data.discs.flatMap((disc) => disc.tracks));
    } catch (error) {
      if (ctx.signal.aborted || mine !== choice) return;
      const gone =
        error instanceof ProblemError && [403, 404].includes(error.status);
      ctx.toast(
        gone
          ? "This album is no longer available to you."
          : "Couldn’t play this album. Try again.",
        { kind: "error" },
      );
    }
  }

  /** The track, album or artist whose menu is open, and where. */
  let asked = $state.raw<{ item: Entry; at: Point }>();
  const menuId = $props.id();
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
              label: "Play",
              onselect: () => {
                play(trackList, trackList.indexOf(item));
              },
            },
          ]
        : []),
      ...(kind === "album"
        ? [
            {
              id: "play",
              label: "Play album",
              onselect: () => void playAlbum(item),
            },
          ]
        : []),
      {
        id: "open",
        label: "Open",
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

  /** The next page of the list they look at. */
  async function page(): Promise<{
    items: Entry[];
    next_cursor?: string | null;
  }> {
    const { signal } = ctx;
    const from = cursor ? { cursor } : {};
    if (collection === "tracks") {
      const search = { ...(file ? { file } : {}), ...(query ? { q: query } : {}) };
      const params = { query: { ...search, ...from } };
      return (await client.GET("/api/music/v1/tracks", { params, signal })).data;
    }
    const params = { query: from };
    if (collection === "artists")
      return (await client.GET("/api/music/v1/artists", { params, signal })).data;
    return (await client.GET("/api/music/v1/albums", { params, signal })).data;
  }

  async function load(more = false) {
    const current = ++generation;
    problem = undefined;
    loading = true;
    if (!more) {
      rows = [];
      detail = undefined;
      cursor = undefined;
    }
    if (!collection) {
      loading = false;
      return;
    }
    try {
      if (id) {
        const found = await one();
        if (current === generation) detail = found;
        return;
      }
      const { items, next_cursor } = await page();
      if (current !== generation) return;
      if (file && items[0]) {
        ctx.navigate("/track/" + items[0].id, { replace: true });
        return;
      }
      rows = [...rows, ...items];
      cursor = next_cursor ?? undefined;
    } catch (error) {
      if (current !== generation) return;
      rows = [];
      cursor = undefined;
      detail = undefined;
      problem =
        error instanceof ProblemError
          ? error
          : new ProblemError(
              {
                type: "urn:stube:problem:internal",
                title: "Couldn’t load music",
              },
              new Response(null, { status: 500 }),
            );
    } finally {
      if (current === generation) loading = false;
    }
  }

  function show(route: Route) {
    const match = matchRoute(
      ["/album/{id}", "/artist/{id}", "/track/{id}", "/play/file/{id}"],
      route.path,
    );
    const candidate = match?.params["id"];
    const kind = match?.pattern.split("/")[1] ?? "";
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
    void load();
  }
  onMount(() => {
    const off = ctx.onRouteChange(show);
    show(ctx.route);
    function refresh() {
      void load();
      void player.check();
    }
    const unfocus = ctx.window.onStateChange((state) => {
      if (state.focused) refresh();
    });
    window.addEventListener("focus", refresh);
    return () => {
      generation++;
      off();
      unfocus();
      window.removeEventListener("focus", refresh);
    };
  });
</script>

{#snippet entry(item: Entry)}
  <Button
    class="music-item"
    variant="quiet"
    data-item={item.id}
    onclick={() => {
      open(item);
    }}
  >
    <span class="row">
      <span class="title">{item.title ?? item.name}</span>
      {#if item.artists?.length}<span>
          {item.artists.map((a) => a.name).join(", ")}
        </span>
      {:else if item.year}<span>{item.year}</span>
      {:else if item.track_count !== undefined}<span>
          {item.track_count}
          {item.track_count === 1 ? "track" : "tracks"}
        </span>{/if}
    </span>
  </Button>
{/snippet}

{#snippet playable(item: Entry, list: Entry[])}
  <div class="track" data-item={item.id}>
    <IconButton
      label={"Play " + (item.title ?? "track")}
      icon="play"
      size="lg"
      onclick={() => {
        play(list, list.indexOf(item));
      }}
    />
    {@render entry(item)}
  </div>
{/snippet}

<section class="music" aria-label="Music library">
  <div
    class="view"
    use:itemMenu={{
      items: "[data-item]",
      ask: (element, at) => {
        const id = element.getAttribute("data-item");
        const item = shown.find((entry) => entry.id === id);
        if (item) asked = { item, at };
        return item !== undefined;
      },
    }}
  >
    <nav aria-label="Library">
      {#each views as view (view)}
        <Button
          variant={collection === view.toLowerCase() ? "primary" : "quiet"}
          aria-current={collection === view.toLowerCase() ? "page" : undefined}
          onclick={() => {
            ctx.navigate("/" + view.toLowerCase());
          }}
        >
          {view}
        </Button>
      {/each}
    </nav>
    {#if collection && !id && !file}<Mounted {ctx} />{/if}
    {#if collection === "tracks" && !id && !file}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          ctx.navigate(
            "/tracks" +
              (draft.trim()
                ? "?" + new URLSearchParams({ q: draft.trim() }).toString()
                : ""),
          );
        }}
      >
        <TextField type="search" label="Track title" bind:value={draft} />
        <Button type="submit">Find</Button>
      </form>
    {/if}
    {#if problem}
      <ProblemView {problem} onretry={() => void load()} />
    {:else if !collection || (file && !loading)}
      <EmptyState
        icon="music"
        title={file ? "Track unavailable" : "Page unavailable"}
        description="Choose a library view to continue."
      />
    {:else if detail}
      <h2>{detail.title ?? detail.name}</h2>
      {#if detail.year}<p>{detail.year}</p>{/if}
      <div>
        {#if albumTracks.length}
          <Button
            variant="primary"
            onclick={() => {
              play(albumTracks);
            }}
          >
            Play album
          </Button>
        {:else if detail.file_name}
          <Button
            variant="primary"
            onclick={() => {
              if (detail) play([detail]);
            }}
          >
            Play
          </Button>
        {/if}
      </div>
      {#each detail.artists ?? [] as artist, position (position)}{@render entry(
          artist,
        )}{/each}
      {#if detail.album}{@render entry(detail.album)}{/if}
      {#if detail.file_name}<p>{detail.file_name}</p>{/if}
      {#each detail.albums ?? [] as album (album.id)}{@render entry(
          album,
        )}{/each}
      {#if detail.appears_on?.length}
        <h3>Appears on</h3>
        {#each detail.appears_on as album (album.id)}{@render entry(
            album,
          )}{/each}
      {/if}
      {#each detail.discs ?? [] as disc (disc.number)}
        <h3>Disc {disc.number}</h3>
        {#each disc.tracks as track (track.id)}
          {@render playable(track, albumTracks)}
        {/each}
      {/each}
    {:else}
      {#each rows as row (row.id)}
        {#if collection === "tracks"}{@render playable(row, rows)}
        {:else}{@render entry(row)}{/if}
      {/each}
      {#if loading}<Spinner label="Loading music" />
      {:else if cursor}<Button onclick={() => void load(true)}>
          Show more
        </Button>
      {:else if !rows.length}
        <EmptyState
          icon="music"
          title={query ? "No matching tracks" : "No " + collection + " yet"}
          description={query
            ? "Try another title."
            : "Add audio files to Files to see them here."}
        />
      {/if}
    {/if}
  </div>
  <Menu
    id="{menuId}-item"
    label="Actions for {asked?.item.title ?? asked?.item.name ?? ''}"
    items={menuItems}
    at={asked?.at ?? null}
    ontoggle={(opened: boolean) => {
      if (!opened) asked = undefined;
    }}
  />
  <Player bind:this={player} {ctx} />
</section>

<style>
  .music {
    box-sizing: border-box;
    height: 100%;
    display: flex;
    flex-direction: column;
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
    overflow-wrap: anywhere;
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
  .view > :global(*) {
    flex: none;
  }
  .track {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .track > :global(button.music-item) {
    flex: 1;
    min-width: 0;
  }
  .view :global(button.music-item) {
    justify-content: space-between;
    min-height: var(--control-lg);
    height: auto;
    padding-block: var(--space-2);
    text-align: start;
  }
  nav,
  form {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    align-items: end;
  }
  form > :global(:first-child) {
    flex: 1;
    min-width: 0;
  }
  .row {
    display: grid;
    width: 100%;
    text-align: start;
    gap: var(--space-1);
    font: var(--type-meta);
  }
  .title {
    color: var(--ink);
    font: var(--type-body-strong);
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
</style>
