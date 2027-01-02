<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Icon, itemMenu, type IconName } from "@stube/ui";
  import {
    coverUrl,
    listAlbums,
    listEvery,
    newLabel,
    LIST_PAGE,
    type AlbumSummary,
  } from "./albums.ts";
  import type { AskAlbum } from "./album-actions.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import { photosTexts } from "./texts/index.ts";

  let {
    api,
    signal,
    current,
    albums,
    people,
    changes,
    onview,
    onpeople,
    onmap,
    onallalbums,
    onalbum,
    onnew,
    onmenu,
    foot,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** "timeline", "favourites", "archive", "people", "map", "albums" or the open album's id. */
    current: string;
    /** Whether the session may use albums, and with them the map. */
    albums: boolean;
    /** Whether the People screen is offered. */
    people: boolean;
    /** Counts what may have changed the lists; they are read again when it moves. */
    changes: number;
    onview: (view: "timeline" | "favourites" | "archive") => void;
    onpeople: () => void;
    onmap: () => void;
    onallalbums: () => void;
    onalbum: (id: string) => void;
    onnew: () => void;
    onmenu: AskAlbum;
    foot?: Snippet | undefined;
  } = $props();

  const texts = photosTexts();
  const views = [
    { id: "timeline", label: texts.nav.timeline, icon: "photos" },
    { id: "favourites", label: texts.sidebar.favourites, icon: "favourite" },
    { id: "archive", label: texts.sidebar.archive, icon: "archive" },
  ] as const satisfies readonly { id: string; label: string; icon: IconName }[];

  /** The most of each list shown here; "All albums" leads to the rest. */
  const SHOWN = 12;
  let own: readonly AlbumSummary[] = $state.raw([]);
  let shared: readonly AlbumSummary[] = $state.raw([]);
  let failed = $state(false);
  let reads = 0;

  async function read(): Promise<boolean> {
    if (!albums) return true;
    const mine = ++reads;
    try {
      const [first, second] = await Promise.all([
        listAlbums(api, null, signal, "owned", SHOWN),
        // Every page: the server orders by the last change, so a new share can be on any of them.
        listEvery(api, signal, "shared", LIST_PAGE),
      ]);
      if (mine !== reads) return true;
      own = first.items;
      shared = second;
      failed = false;
      return true;
    } catch {
      if (signal.aborted) return true;
      if (mine === reads) failed = true;
      return false;
    }
  }

  /** Shared albums with something new first, each part in the server's order. */
  const sharedShown = $derived.by(() => {
    const first = [
      ...shared.filter((item) => newLabel(item, texts) !== null),
      ...shared.filter((item) => newLabel(item, texts) === null),
    ];
    const shown = first.slice(0, SHOWN);
    // The open album keeps its row when looking at it takes it out of the new ones.
    const open = first.find((item) => item.id === current);
    if (open && !shown.includes(open)) shown[SHOWN - 1] = open;
    return shown;
  });

  /** An open album with no row here is marked at "All albums". */
  const unlisted = $derived(
    !["timeline", "favourites", "archive", "people", "map", "albums"].includes(
      current,
    ) &&
      !own.some((item) => item.id === current) &&
      !sharedShown.some((item) => item.id === current),
  );

  onMount(() => keepFresh(read, LIST_MS));
  $effect(() => {
    // Reads at the start and whenever something may have changed them.
    if (changes >= 0) void untrack(read);
  });
</script>

{#snippet place(
  id: string,
  label: string,
  icon: IconName,
  choose: () => void,
  also: boolean = false,
)}
  <button
    type="button"
    class="row"
    data-section={id}
    aria-current={current === id || also ? "page" : undefined}
    onclick={choose}
  >
    <Icon name={icon} size="sm" /><span class="name">{label}</span>
  </button>
{/snippet}

{#snippet album(item: AlbumSummary, note: string | null)}
  <li>
    <button
      type="button"
      class="row"
      data-album-row={item.id}
      title={item.title}
      aria-current={current === item.id ? "page" : undefined}
      onclick={() => {
        onalbum(item.id);
      }}
    >
      <span class="cover">
        {#if item.cover}<img
            src={coverUrl(api, item.cover)}
            alt=""
            loading="lazy"
          />{/if}
      </span>
      <span class="name album">{item.title}</span>
      {#if note}<span class="note">{note}</span>{/if}
    </button>
  </li>
{/snippet}

<nav class="sidebar" data-photos-sections aria-label={texts.nav.sections}>
  <div
    class="scroll"
    {@attach itemMenu({
      items: "[data-album-row]",
      ask: (item, at) => {
        const album = [...own, ...shared].find(
          ({ id }) => id === item.getAttribute("data-album-row"),
        );
        return album !== undefined && onmenu(album, at);
      },
    })}
  >
    {#each views as view (view.id)}
      {@render place(view.id, view.label, view.icon, () => {
        onview(view.id);
      })}
    {/each}
    {#if people}{@render place(
        "people",
        texts.nav.people,
        "people",
        onpeople,
      )}{/if}
    {#if albums}
      {@render place("map", texts.nav.map, "map", onmap)}
      <div class="albums-head">
        <h2>{texts.nav.albums}</h2>
        <button
          type="button"
          class="add"
          aria-label={texts.sidebar.newAlbum}
          title={texts.sidebar.newAlbum}
          onclick={onnew}
        >
          +
        </button>
      </div>
      {@render place(
        "albums",
        texts.sidebar.allAlbums,
        "grid",
        onallalbums,
        unlisted,
      )}
      <ul>
        {#each own as item (item.id)}
          {@render album(
            item,
            (current === item.id ? null : newLabel(item, texts)) ??
              String(item.count),
          )}
        {/each}
      </ul>
      {#if shared.length > 0}
        <h2>{texts.sidebar.sharedWithMe}</h2>
        <ul>
          {#each sharedShown as item (item.id)}
            {@render album(
              item,
              current === item.id ? null : newLabel(item, texts),
            )}
          {/each}
        </ul>
      {/if}
      {#if failed && own.length + shared.length === 0}
        <p class="failed">{texts.sidebar.albumsFailed}</p>
      {/if}
    {/if}
  </div>
  {#if foot}<div class="foot">{@render foot()}</div>{/if}
</nav>

<style>
  .sidebar {
    box-sizing: border-box;
    display: flex;
    flex: none;
    flex-direction: column;
    /* Large text needs a wider line, but the photos keep most of the window. */
    inline-size: calc(
      (var(--space-16) * 3 + var(--space-6)) *
        clamp(1, var(--text-scale, 1), 1.35)
    );
    min-block-size: 0;
    border-inline-end: 1px solid var(--line);
    background: var(--surface-sunken);
  }
  .scroll {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-1);
    min-block-size: 0;
    padding: var(--space-3) var(--space-2);
    overflow-y: auto;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  h2 {
    margin: var(--space-3) 0 var(--space-1);
    padding: 0 var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .row {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-3);
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }
  .row:hover {
    background: var(--surface-hover);
  }
  .row:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .row[aria-current="page"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-weight: bold;
  }
  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* The names of albums are a person's own and long: two lines, and the rest as a tooltip. */
  .name.album {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    margin-block: var(--space-1);
    hyphens: auto;
    overflow-wrap: anywhere;
    white-space: normal;
  }
  .cover {
    flex: none;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--surface-hover);
  }
  .cover img {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    object-fit: cover;
  }
  .note {
    flex: none;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    font-variant-numeric: tabular-nums;
  }
  .albums-head {
    display: flex;
    flex: none;
    align-items: flex-end;
    justify-content: space-between;
  }
  .add {
    flex: none;
    inline-size: var(--control-sm);
    block-size: var(--control-sm);
    padding: 0;
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink-muted);
    font: var(--type-heading);
    cursor: pointer;
  }
  .add:hover {
    background: var(--surface-hover);
  }
  .add:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .failed {
    margin: 0;
    padding: 0 var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .foot {
    padding: var(--space-2);
    border-block-start: 1px solid var(--line);
  }
</style>
