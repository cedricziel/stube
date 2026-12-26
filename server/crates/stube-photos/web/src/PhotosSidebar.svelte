<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Icon, type IconName } from "@stube/ui";
  import { coverUrl, listEvery, newLabel, type AlbumSummary } from "./albums.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";

  let {
    api,
    signal,
    current,
    albums,
    changes,
    onview,
    onallalbums,
    onalbum,
    onnew,
    foot,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** "timeline", "favourites", "archive", "albums" or the open album's id. */
    current: string;
    /** Whether the session may use albums. */
    albums: boolean;
    /** Counts what may have changed the lists; they are read again when it moves. */
    changes: number;
    onview: (view: "timeline" | "favourites" | "archive") => void;
    onallalbums: () => void;
    onalbum: (id: string) => void;
    onnew: () => void;
    foot?: Snippet | undefined;
  } = $props();

  const views = [
    { id: "timeline", label: "Timeline", icon: "photos" },
    { id: "favourites", label: "Favourites", icon: "favourite" },
    { id: "archive", label: "Archive", icon: "archive" },
  ] as const satisfies readonly { id: string; label: string; icon: IconName }[];

  /** The most the server gives at once; a page of the Albums screen is smaller. */
  const PAGE = 200;
  let own: readonly AlbumSummary[] = $state.raw([]);
  let shared: readonly AlbumSummary[] = $state.raw([]);
  let failed = $state(false);
  let reads = 0;

  async function read(): Promise<boolean> {
    if (!albums) return true;
    const mine = ++reads;
    try {
      const [first, second] = await Promise.all([
        listEvery(api, signal, "owned", PAGE),
        listEvery(api, signal, "shared", PAGE),
      ]);
      if (mine !== reads) return true;
      own = first;
      shared = second;
      failed = false;
      return true;
    } catch {
      if (signal.aborted) return true;
      if (mine === reads) failed = true;
      return false;
    }
  }

  /** An open album that is not on either list still has a place to be marked. */
  const unlisted = $derived(
    !["timeline", "favourites", "archive", "albums"].includes(current) &&
      !own.some((item) => item.id === current) &&
      !shared.some((item) => item.id === current),
  );

  onMount(() => keepFresh(read, LIST_MS));
  $effect(() => {
    // Reads at the start and whenever something may have changed them.
    if (changes >= 0) void untrack(read);
  });
</script>

{#snippet place(id: string, label: string, icon: IconName, choose: () => void, also: boolean = false)}
  <button
    type="button"
    class="row"
    data-section={id}
    aria-current={current === id || also ? "page" : undefined}
    onclick={choose}><Icon name={icon} size="sm" /><span class="name">{label}</span></button
  >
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
        {#if item.cover}<img src={coverUrl(api, item.cover)} alt="" loading="lazy" />{/if}
      </span>
      <span class="name">{item.title}</span>
      {#if note}<span class="note">{note}</span>{/if}
    </button>
  </li>
{/snippet}

<nav class="sidebar" aria-label="Photos sections">
  <div class="scroll">
    {#each views as view (view.id)}
      {@render place(view.id, view.label, view.icon, () => {
        onview(view.id);
      })}
    {/each}
    {#if albums}
      <h2>Albums</h2>
      {@render place("albums", "All albums", "grid", onallalbums, unlisted)}
      <ul>
        {#each own as item (item.id)}
          {@render album(item, String(item.count))}
        {/each}
      </ul>
      {#if shared.length > 0}
        <h2>Shared with me</h2>
        <ul>
          {#each shared as item (item.id)}
            {@render album(item, current === item.id ? null : newLabel(item))}
          {/each}
        </ul>
      {/if}
      {#if failed && own.length + shared.length === 0}
        <p class="failed">The albums could not be loaded.</p>
      {/if}
      <button type="button" class="row new" onclick={onnew}>+ New album</button>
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
    inline-size: calc(var(--space-16) * 3 + var(--space-6));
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
  .new {
    color: var(--ink-muted);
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
