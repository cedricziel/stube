<script lang="ts">
  import { onDestroy } from "svelte";
  import type { SvelteSet } from "svelte/reactivity";
  import type { ApiAccess } from "@stube/sdk";
  import { Icon } from "@stube/ui";
  import {
    assetLabel,
    thumbnailPath,
    thumbnailUrl,
    thumbHashDataUrl,
    tileId,
    type TimelineAsset,
  } from "./timeline.ts";
  import { photosTexts } from "./texts/index.ts";

  /**
   * One photo of a grid: the placeholder, then the thumbnail, or a "Preview unavailable" tile once
   * the thumbnail failed, and the selection mark while a selection is being made. The grid places it
   * (`top`, `left` and `width` in the grid's own units) and owns which photo is active; a thumbnail
   * that failed is remembered in `failed` by its URL, so a tile that is drawn again stays failed.
   */
  let {
    asset,
    api,
    locale,
    failed,
    top,
    left,
    width,
    height,
    active = false,
    picked = false,
    selecting = false,
    fresh = false,
    position,
    of,
    corners,
  }: {
    asset: TimelineAsset;
    api: ApiAccess;
    /** The member's language, for dates. */
    locale?: string | undefined;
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
    /** New to the member: marked, and said in the tile's name. */
    fresh?: boolean;
    /** Its place in the whole list, from 1, for a list that is not loaded to its end. */
    position?: number | undefined;
    /** How many the whole list holds; -1 where that is not known. */
    of?: number | undefined;
    /** Set in rows, which space the tiles themselves: the corners this tile rounds. */
    corners?: string;
  } = $props();

  const texts = photosTexts();
  const length = $derived.by(() => {
    if (asset.kind !== "video" || !asset.duration_ms) return null;
    const seconds = Math.max(1, Math.round(asset.duration_ms / 1000));
    const two = (n: number): string => String(n).padStart(2, "0");
    const hours = Math.floor(seconds / 3600);
    const minutes = Math.floor(seconds / 60) % 60;
    return hours
      ? `${String(hours)}:${two(minutes)}:${two(seconds % 60)}`
      : `${String(minutes)}:${two(seconds % 60)}`;
  });

  const placeholder = $derived(thumbHashDataUrl(asset.thumbhash));
  const thumbnail = $derived(thumbnailUrl(api, asset));
  const unavailable = $derived(failed.has(thumbnail));
  /** The thumbnail that has arrived: a picture with holes must not show its blurred copy through them. */
  let arrived: string | null = $state(null);

  /** Why the thumbnail did not load is being asked, or the server is still making it. */
  let waiting: "asking" | "pending" | null = $state(null);
  /** The server had it, so one more failure is the browser's and final. */
  let again = false;
  let stop: (() => void) | undefined;
  /** The tile left the grid: nothing may start asking for it any more. */
  let gone = false;
  let element: HTMLElement | undefined = $state();
  onDestroy(() => {
    gone = true;
  });

  $effect(() => {
    // A new thumbnail starts over, and a tile that leaves stops asking.
    if (!thumbnail) return undefined;
    return () => {
      stop?.();
      waiting = null;
      again = false;
    };
  });

  async function broke(url: string): Promise<void> {
    if (again) {
      failed.add(url);
      return;
    }
    waiting = "asking";
    const path = thumbnailPath(asset);
    const gaveUp = (): void => {
      waiting = null;
      failed.add(url);
    };
    try {
      const { awaitPreview } = await import("./preview-wait.ts");
      if (gone || url !== thumbnail || !element) return;
      stop = awaitPreview(api, path, element, {
        pending: () => (waiting = "pending"),
        ready: () => {
          again = true;
          waiting = null;
        },
        none: gaveUp,
      });
    } catch {
      gaveUp();
    }
  }
</script>

<div
  bind:this={element}
  id={tileId(asset)}
  class="tile"
  class:active
  class:selected={picked}
  class:flush={corners !== undefined}
  style:--corners={corners}
  role="option"
  aria-selected={picked}
  aria-posinset={position}
  aria-setsize={of}
  tabindex="-1"
  aria-label={[
    assetLabel(asset, locale, texts),
    length,
    asset.favourite && texts.asset.favourite,
    unavailable
      ? texts.asset.previewUnavailableNamed
      : waiting === "pending" && texts.asset.previewPending,
    fresh && texts.asset.fresh,
  ]
    .filter(Boolean)
    .join(", ")}
  style:top="{top}px"
  style:left="{left}%"
  style:width="{width}%"
  style:height="{height}px"
>
  {#if unavailable}
    <div class="unavailable">
      <span class="unavailable-content" aria-hidden="true">
        <Icon name="photos" />
        <span class="unavailable-label">{texts.asset.previewUnavailable}</span>
      </span>
    </div>
  {:else if waiting}
    {#if placeholder}
      <img class="placeholder" src={placeholder} alt="" aria-hidden="true" />
    {:else}
      <div class="unavailable" aria-hidden="true"><Icon name="photos" /></div>
    {/if}
  {:else}
    {#if placeholder && arrived !== thumbnail}
      <img class="placeholder" src={placeholder} alt="" aria-hidden="true" />
    {/if}
    <img
      class="thumbnail"
      src={thumbnail}
      alt={assetLabel(asset, locale, texts)}
      loading="lazy"
      onload={() => {
        arrived = thumbnail;
        failed.delete(thumbnail);
      }}
      onerror={() => void broke(thumbnail)}
    />
  {/if}
  {#if asset.favourite}
    <span class="badge favourite" aria-hidden="true">
      <Icon name="favourite" size="sm" />
    </span>
  {/if}
  {#if fresh}
    <span class="badge new" data-new aria-hidden="true">
      {texts.asset.mark}
    </span>
  {/if}
  {#if asset.kind === "video"}
    <span class="badge video" aria-hidden="true">
      <Icon name="play" size="sm" />{#if length}<span>{length}</span>{/if}
    </span>
  {/if}
  {#if selecting}
    <span class="mark" aria-hidden="true">
      {#if picked}<Icon name="check" size="sm" />{/if}
    </span>
  {/if}
</div>

<style>
  .tile {
    /* A long press asks for the menu, not for the browser's own sheet over the picture. */
    -webkit-touch-callout: none;
    user-select: none;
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
    overflow-wrap: anywhere;
    text-align: center;
  }
  .badge {
    position: absolute;
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0 var(--space-1);
    border-radius: var(--radius-sm);
    background: var(--media);
    color: var(--on-media);
    font: var(--type-meta);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .badge.favourite {
    inset-block-start: var(--space-2);
    inset-inline-end: var(--space-2);
    z-index: 1;
  }
  .badge.video {
    inset-block-end: var(--space-2);
    inset-inline-end: var(--space-2);
    z-index: 1;
  }
  .badge.new {
    inset-block-end: var(--space-2);
    inset-inline-start: var(--space-2);
    z-index: 1;
    background: var(--accent);
    color: var(--on-accent);
  }
  .tile.flush {
    padding: 0;
  }
  .tile.flush img,
  .tile.flush .unavailable {
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: var(--corners);
  }
  .tile.flush.selected {
    box-shadow: none;
  }
  /* The frame lies over the picture: accent outside, a light line inside it. */
  .tile.flush.selected::before {
    content: "";
    position: absolute;
    z-index: 1;
    inset: 0;
    border: 2px solid var(--accent);
    border-radius: var(--corners);
    box-shadow: inset 0 0 0 1px var(--surface-raised);
    pointer-events: none;
  }
  .tile.flush .mark {
    z-index: 2;
  }
  .tile.flush.active::after {
    inset: 0;
    border-radius: var(--corners);
    z-index: 2;
  }
  .tile .placeholder {
    filter: blur(var(--space-1));
    /* A blur reaches past its picture: cut it to the picture's own shape. */
    clip-path: inset(0 round var(--corners, var(--radius-md)));
  }
  /* Until the thumbnail is drawn, the placeholder behind it is what shows. */
  .tile .placeholder + .thumbnail {
    background: none;
  }
  .tile .thumbnail {
    transition: opacity var(--duration-fast) var(--easing-standard);
  }
  .tile .thumbnail:not([src]) {
    opacity: 0;
  }
</style>
