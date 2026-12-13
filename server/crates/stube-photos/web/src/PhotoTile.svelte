<script lang="ts">
  import type { SvelteSet } from "svelte/reactivity";
  import type { ApiAccess } from "@stube/sdk";
  import { Icon } from "@stube/ui";
  import {
    assetLabel,
    PREVIEW_UNAVAILABLE,
    PREVIEW_UNAVAILABLE_SUFFIX,
    thumbnailUrl,
    thumbHashDataUrl,
    tileId,
    type TimelineAsset,
  } from "./timeline.ts";

  /**
   * One photo of a grid: the placeholder, then the thumbnail, or a "Preview unavailable" tile once
   * the thumbnail failed, and the selection mark while a selection is being made. The grid places it
   * (`top`, `left` and `width` in the grid's own units) and owns which photo is active; a thumbnail
   * that failed is remembered in `failed` by its URL, so a tile that is drawn again stays failed.
   */
  let {
    asset,
    api,
    failed,
    top,
    left,
    width,
    height,
    active = false,
    picked = false,
    selecting = false,
  }: {
    asset: TimelineAsset;
    api: ApiAccess;
    failed: SvelteSet<string>;
    /** Pixels from the top of the grid. */
    top: number;
    /** Percent from the grid's left edge. */
    left: number;
    /** Percent of the grid's width. */
    width: number;
    /** Pixels. */
    height: number;
    active?: boolean;
    picked?: boolean;
    selecting?: boolean;
  } = $props();

  const placeholder = $derived(thumbHashDataUrl(asset.thumbhash));
  const thumbnail = $derived(thumbnailUrl(api, asset));
  const unavailable = $derived(failed.has(thumbnail));
</script>

<div
  id={tileId(asset)}
  class="tile"
  class:active
  class:selected={picked}
  role="option"
  aria-selected={picked}
  tabindex="-1"
  aria-label="{assetLabel(asset)}{unavailable ? PREVIEW_UNAVAILABLE_SUFFIX : ''}"
  style:top="{top}px"
  style:left="{left}%"
  style:width="{width}%"
  style:height="{height}px"
>
  {#if unavailable}
    <div class="unavailable">
      <span class="unavailable-content" aria-hidden="true">
        <Icon name="photos" />
        <span class="unavailable-label">{PREVIEW_UNAVAILABLE}</span>
      </span>
    </div>
  {:else}
    {#if placeholder}
      <img class="placeholder" src={placeholder} alt="" aria-hidden="true" />
    {/if}
    <img
      class="thumbnail"
      src={thumbnail}
      alt={assetLabel(asset)}
      loading="lazy"
      onload={() => failed.delete(thumbnail)}
      onerror={() => failed.add(thumbnail)}
    />
  {/if}
  {#if selecting}
    <span class="mark" aria-hidden="true">{#if picked}<Icon name="check" size="sm" />{/if}</span>
  {/if}
</div>

<style>
  .tile {
    position: absolute;
    box-sizing: border-box;
    padding: var(--space-1);
  }
  .tile.selected {
    box-shadow: inset 0 0 0 var(--space-1) var(--accent);
  }
  .tile .mark {
    position: absolute;
    inset-block-start: var(--space-2);
    inset-inline-start: var(--space-2);
    display: grid;
    place-items: center;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    border: 2px solid var(--surface-raised);
    border-radius: 50%;
    background: var(--surface-sunken);
    color: var(--surface-raised);
  }
  .tile.selected .mark {
    background: var(--accent);
  }
  .tile.active::after {
    content: "";
    position: absolute;
    inset: var(--space-1);
    border-radius: var(--radius-md);
    pointer-events: none;
  }
  :global([role="listbox"]:focus-visible) .tile.active::after {
    box-shadow: var(--focus-ring);
  }
  .tile img,
  .tile .unavailable {
    position: absolute;
    inset: var(--space-1);
    width: calc(100% - var(--space-2));
    height: calc(100% - var(--space-2));
    border-radius: var(--radius-md);
    object-fit: cover;
    background: var(--surface-sunken);
  }
  .tile .unavailable {
    box-sizing: border-box;
    display: grid;
    place-items: center;
    padding: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .unavailable-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-1);
    max-width: 100%;
  }
  .unavailable-label {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile .placeholder {
    filter: blur(var(--space-1));
  }
  .tile .thumbnail {
    transition: opacity var(--duration-fast) var(--easing-standard);
  }
  .tile .thumbnail:not([src]) {
    opacity: 0;
  }
</style>
