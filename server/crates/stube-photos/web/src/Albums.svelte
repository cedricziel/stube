<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import { Button, EmptyState, Icon, ProblemView, Spinner } from "@stube/ui";
  import {
    albumPath,
    ALBUMS_PATH,
    countLabel,
    coverUrl,
    listAlbums,
    stamp,
    type AlbumDetail,
    type AlbumRoute,
    type AlbumSummary,
  } from "./albums.ts";
  import AlbumDetailScreen from "./AlbumDetail.svelte";
  import NewAlbumDialog from "./NewAlbumDialog.svelte";

  let {
    api,
    signal,
    route,
    onnavigate,
    openFile,
    onannounce,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** What the route asks of the section: the list, one album, or an album that is not there. */
    route: AlbumRoute;
    /** Moves to a path of this module. */
    onnavigate: (path: string) => void;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    /** Says something through the page's status region. */
    onannounce: (message: string) => void;
  } = $props();

  let section: HTMLElement | undefined = $state();
  let creating = $state(false);

  let items: readonly AlbumSummary[] = $state([]);
  let nextCursor: string | null = $state(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);
  let heading: HTMLElement | undefined = $state();
  let moreArea: HTMLElement | undefined = $state();

  const controller = new AbortController();
  const stop = () => {
    controller.abort();
  };
  /** The list is read when it is first on screen; an album opened directly leaves it for later. */
  let listStarted = false;
  onMount(() => {
    signal.addEventListener("abort", stop);
    return () => {
      signal.removeEventListener("abort", stop);
      stop();
    };
  });

  $effect(() => {
    if (route.kind !== "list") {
      returnTo = route.kind === "detail" ? route.id : "";
      return;
    }
    if (!listStarted) {
      listStarted = true;
      untrack(() => {
        void load();
      });
    } else if (returnTo !== null) {
      void returnFocus();
    }
  });

  /**
   * The album the member came back from, or "" for one that is not there; the list puts focus on
   * its tile, or on the heading when that tile is not on the list.
   */
  let returnTo: string | null = null;

  async function returnFocus(): Promise<void> {
    if (returnTo === null || status === "loading") return;
    const album = returnTo;
    returnTo = null;
    await tick();
    if (controller.signal.aborted || route.kind !== "list") return;
    // A list that was read late must not pull focus from where the member has gone meanwhile.
    const held = document.activeElement;
    if (held !== null && held !== document.body && !section?.contains(held)) return;
    (
      (album ? section?.querySelector<HTMLElement>(`[data-album-id="${album}"]`) : null) ??
      section?.querySelector<HTMLElement>("[data-albums-heading]")
    )?.focus();
  }

  /** A failure without a problem type of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown): ProblemError => {
    if (error instanceof ProblemError && error.type !== "about:blank") return error;
    const failure = error instanceof ProblemError ? error : null;
    return new ProblemError(
      {
        type: "urn:stube:problem:internal",
        title: failure?.title ?? "The albums could not be loaded",
        status: failure?.status ?? 500,
        detail: failure?.detail,
      },
      new Response(null, { status: failure?.status ?? 500 }),
    );
  };

  async function load(): Promise<void> {
    status = "loading";
    problem = null;
    try {
      const page = await listAlbums(api, null, controller.signal);
      read(page.items);
      items = page.items;
      nextCursor = page.nextCursor;
      status = "ready";
    } catch (error) {
      if (controller.signal.aborted) return;
      problem = asProblem(error);
      status = "error";
    }
    void returnFocus();
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    more = "loading";
    moreProblem = null;
    try {
      const page = await listAlbums(api, nextCursor, controller.signal);
      const holdsFocus = moreArea?.contains(document.activeElement) ?? false;
      // A page can repeat an album that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      const added = page.items.filter((item) => !shown.has(item.id));
      read(added);
      items = [...items, ...added];
      nextCursor = page.nextCursor;
      more = "idle";
      if (holdsFocus && page.nextCursor === null) {
        await tick();
        heading?.focus();
        onannounce("All albums shown");
      }
    } catch (error) {
      if (controller.signal.aborted) return;
      moreProblem = asProblem(error);
      more = "error";
      onannounce("Couldn't load more albums");
    }
  }

  /**
   * What the list knows of how new each of its entries is. A list read carries no revision, so an
   * entry starts with none and the point at which that read answered; an album answer then moves it
   * on to its revision.
   */
  const seen: Record<string, { revision: number | null; readAt: number } | undefined> = {};

  /** A read of the list answered: what it shows is the albums as they were before that moment. */
  function read(listed: readonly AlbumSummary[]): void {
    const readAt = stamp();
    for (const item of listed) seen[item.id] = { revision: null, readAt };
  }

  /**
   * An edit moves the album to the top of the list under its new words, as the server orders it by
   * its last change. An album the list does not hold is left out: it is read with the list.
   *
   * An answer applies only if it is newer than what the list shows. Against an entry that came from
   * an album answer, that is a higher revision. Against one that came from a list read, which has
   * no revision, it is a request sent after that read answered: it was settled after the read's
   * snapshot. Time stamps play no part: `now()` is the start of a transaction, which can be earlier
   * for the edit that committed later. `sentAt` is when the request that brought `album` was sent.
   */
  function edited(album: AlbumDetail, sentAt: number): void {
    const held = items.find((item) => item.id === album.id);
    const entry = seen[album.id];
    if (!held || !entry) return;
    const newer = entry.revision === null ? sentAt > entry.readAt : album.revision > entry.revision;
    if (!newer) return;
    entry.revision = album.revision;
    items = [
      {
        ...held,
        title: album.title,
        description: album.description,
        cover: album.cover,
        updated_at: album.updated_at,
      },
      ...items.filter((item) => item.id !== album.id),
    ];
  }

  /** The album a create made while the list was in error; the list is read again for it. */
  let recovering: AlbumSummary | null = null;

  /**
   * A new album goes to the top of the list as it is, with no read of the list. From the error
   * state there is no list to put it in, so the list is read again instead.
   */
  function inserted(album: AlbumSummary): void {
    if (status === "error") {
      recovering = album;
      void recover(album);
      return;
    }
    read([album]);
    items = [album, ...items.filter((item) => item.id !== album.id)];
    onannounce("Album created");
  }

  /**
   * Reads the list again after a create from the error state. The album exists either way: if the
   * read works, its tile takes focus; if not, the problem stays, and the heading takes it.
   */
  async function recover(album: AlbumSummary): Promise<void> {
    await load();
    if (recovering?.id === album.id) recovering = null;
    if (controller.signal.aborted) return;
    onannounce("Album created");
    await focusAlbum(album, true);
  }

  async function focusAlbum(album: AlbumSummary, recovered = false): Promise<void> {
    // The dialog closing is not the end of a create that is still reading the list again.
    if (!recovered && recovering?.id === album.id) return;
    await tick();
    // With no tile to take it, the heading does; the button that opened the dialog may be gone.
    (
      section?.querySelector<HTMLElement>(`[data-album-id="${album.id}"]`) ??
      section?.querySelector<HTMLElement>("[data-albums-heading]")
    )?.focus();
  }
</script>

{#snippet newAlbum()}
  <Button
    variant="primary"
    onclick={() => {
      creating = true;
    }}>New album</Button
  >
{/snippet}

{#if route.kind !== "list"}
  <AlbumDetailScreen
    {api}
    {signal}
    id={route.kind === "detail" ? route.id : null}
    onback={() => {
      onnavigate(ALBUMS_PATH);
    }}
    {openFile}
    {onannounce}
    onedited={edited}
  />
{:else}
<section
  bind:this={section}
  class="albums"
  aria-label="Albums"
  aria-busy={status === "loading" || undefined}
>
  <div class="head">
    <h1 class="heading" tabindex="-1" data-albums-heading bind:this={heading}>Albums</h1>
    {#if (status === "ready" && items.length > 0) || status === "error"}{@render newAlbum()}{/if}
  </div>
  {#if status === "loading"}
    <div class="state"><Spinner label="Loading albums" /></div>
  {:else if status === "error" && problem}
    <div class="state"><ProblemView {problem} onretry={load} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState
        icon="photos"
        title="No albums yet"
        description="Albums you create show up here."
        actions={newAlbum}
      />
    </div>
  {:else}
    <ul class="grid">
      {#each items as album (album.id)}
        <li>
          <button
            type="button"
            class="tile"
            data-album-id={album.id}
            onclick={() => {
              onnavigate(albumPath(album.id));
            }}
          >
            <span class="cover">
              {#if album.cover}
                <img src={coverUrl(api, album.cover)} alt="" loading="lazy" />
              {:else}
                <span class="placeholder"><Icon name="photos" size="lg" /></span>
              {/if}
            </span>
            <span class="title">{album.title}</span>
            <span class="count">{countLabel(album.count)}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if more === "error" && moreProblem}
      <p class="more-problem">{moreProblem.title}</p>
    {/if}
    {#if nextCursor !== null}
      <div class="more" bind:this={moreArea}>
        <Button loading={more === "loading"} onclick={showMore}>Show more albums</Button>
      </div>
    {/if}
  {/if}
</section>
{/if}

<NewAlbumDialog
  bind:open={creating}
  {api}
  signal={controller.signal}
  oncreated={inserted}
  onfocus={focusAlbum}
  onfailed={onannounce}
/>

<style>
  .albums {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
    min-height: 0;
    padding: var(--space-4) var(--space-6);
    overflow-y: auto;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }
  .tile:focus-visible {
    outline: none;
    border-radius: var(--radius-md);
    box-shadow: var(--focus-ring);
  }
  .heading {
    margin: 0;
    outline: none;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .state {
    display: grid;
    place-items: center;
    flex: 1;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-16) * 2), 1fr));
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    inline-size: 100%;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .cover {
    display: block;
    aspect-ratio: 1;
    overflow: hidden;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
  }
  .cover img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .placeholder {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--ink-muted);
  }
  .title {
    overflow: hidden;
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count,
  .more-problem {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .more {
    display: flex;
    justify-content: center;
  }
</style>
