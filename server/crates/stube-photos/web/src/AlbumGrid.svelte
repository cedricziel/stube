<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Icon, itemMenu } from "@stube/ui";
  import type { AskAlbum } from "./album-actions.ts";
  import { coverUrl, newLabel, type AlbumSummary } from "./albums.ts";

  /** The albums of a list as tiles: cover, title and one line under them. */
  let {
    api,
    items,
    onopen,
    caption,
    marker = newLabel,
    onmenu,
  }: {
    api: ApiAccess;
    items: readonly AlbumSummary[];
    onopen: (id: string) => void;
    /** The line under an album's title. */
    caption: (album: AlbumSummary) => string;
    /** What the tile says is new, or null. */
    marker?: (album: AlbumSummary) => string | null;
    onmenu?: AskAlbum | undefined;
  } = $props();
</script>

<ul
  class="grid"
  use:itemMenu={{
    items: "[data-album-id]",
    ask: (item, at) => {
      const album = items.find(({ id }) => id === item.getAttribute("data-album-id"));
      return album !== undefined && (onmenu?.(album, at) ?? false);
    },
  }}
>
  {#each items as album (album.id)}
    <li>
      <button
        type="button"
        class="tile"
        data-album-id={album.id}
        onclick={() => {
          onopen(album.id);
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
        {#if marker(album)}<span class="new" data-new>{marker(album)}</span>{/if}
        <span class="count">{caption(album)}</span>
      </button>
    </li>
  {/each}
</ul>

<style>
  .tile:focus-visible {
    outline: none;
    border-radius: var(--radius-md);
    box-shadow: var(--focus-ring);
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
    position: relative;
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
  .new {
    position: absolute;
    inset-block-start: var(--space-2);
    inset-inline-start: var(--space-2);
    padding: 0 var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .count {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
