<script lang="ts">
  import Cover from "./Cover.svelte";
  import { itemMenu, type Point } from "./item-menu.ts";
  import type { CoverItem, IconName } from "./types.ts";

  /** Albums as tiles: cover, title and one line under them. People have a round cover. */
  let {
    items,
    icon,
    shape = "square",
    onopen,
    onmenu,
    keyAttribute = "data-key",
  }: {
    items: readonly CoverItem[];
    /** What a tile without a cover shows. */
    icon: IconName;
    shape?: "square" | "round";
    onopen: (key: string) => void;
    /** Opens the menu of a tile; false when there is nothing to offer. */
    onmenu?: ((key: string, at: Point) => boolean) | undefined;
    /** Carries the key on the tile's button, so that a screen can give the focus back to it. */
    keyAttribute?: `data-${string}`;
  } = $props();
</script>

<ul
  class="grid"
  class:people={shape === "round"}
  use:itemMenu={{
    items: "li > button",
    ask: (tile, at) => {
      const key = tile.getAttribute(keyAttribute);
      return key !== null && (onmenu?.(key, at) ?? false);
    },
  }}
>
  {#each items as item (item.key)}
    <li>
      <button
        type="button"
        class="tile"
        class:round={shape === "round"}
        {...{ [keyAttribute]: item.key }}
        onclick={() => {
          onopen(item.key);
        }}
      >
        <Cover src={item.cover} {icon} {shape} />
        <span class="title">{item.title}</span>
        {#if item.marker}<span class="new" data-new>{item.marker}</span>{/if}
        {#if item.caption}<span class="count">{item.caption}</span>{/if}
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
    grid-template-columns: repeat(
      auto-fill,
      minmax(calc(var(--space-16) * 2), 1fr)
    );
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  /* A face is known at a smaller size than an album: three stand side by side on a phone. */
  .people {
    grid-template-columns: repeat(
      auto-fill,
      minmax(calc(var(--space-16) + var(--space-8)), 1fr)
    );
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
  .round {
    text-align: center;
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
