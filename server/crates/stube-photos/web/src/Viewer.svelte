<script module lang="ts">
  function duration(ms: number): string {
    const seconds = Math.round(ms / 1000);
    return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
  }
</script>

<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { ApiAccess } from "@stube/sdk";
  import { Dialog, Icon, IconButton } from "@stube/ui";
  import {
    assetLabel,
    PREVIEW_UNAVAILABLE,
    previewUrl,
    thumbHashDataUrl,
    type TimelineAsset,
  } from "./timeline.ts";

  let {
    open = $bindable(false),
    assetId = $bindable(null),
    items,
    api,
    onclose,
  }: {
    open?: boolean;
    /** The asset shown; arrows move it through `items`. */
    assetId?: string | null;
    /** The loaded assets in timeline order. */
    items: readonly TimelineAsset[];
    api: ApiAccess;
    onclose?: () => void;
  } = $props();

  const failed = new SvelteSet<string>();
  const index = $derived(items.findIndex((item) => item.id === assetId));
  const asset = $derived(items[index]);

  function move(delta: number): void {
    const next = items[index + delta];
    if (next) assetId = next.id;
  }

  $effect(() => {
    if (open && !asset) open = false;
  });

  function onkeydown(event: KeyboardEvent): void {
    if (!open || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "ArrowLeft") move(-1);
    else if (event.key === "ArrowRight") move(1);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window {onkeydown} />

<Dialog
  bind:open
  fullscreen
  title={asset ? assetLabel(asset) : "Photo"}
  description={asset ? `${String(index + 1)} of ${String(items.length)} loaded` : undefined}
  {onclose}
>
  {#if asset}
    {@const src = previewUrl(api, asset)}
    {@const placeholder = thumbHashDataUrl(asset.thumbhash)}
    <div class="stage">
      {#if failed.has(src)}
        <div class="unavailable">
          <Icon name="photos" size="lg" />
          <span>{PREVIEW_UNAVAILABLE}</span>
        </div>
      {:else}
        {#if placeholder}
          <img class="placeholder" src={placeholder} alt="" aria-hidden="true" />
        {/if}
        <img
          class="preview"
          {src}
          alt={assetLabel(asset)}
          onerror={() => failed.add(src)}
        />
      {/if}
      {#if asset.kind === "video"}
        <span class="badge">
          Video{#if asset.duration_ms}<span class="duration"> · {duration(asset.duration_ms)}</span>{/if}
        </span>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    <IconButton class="nav" label="Previous photo" icon="chevron-left" aria-disabled={index <= 0} onclick={() => { move(-1); }} />
    <IconButton class="nav" label="Next photo" icon="chevron-right" aria-disabled={index >= items.length - 1} onclick={() => { move(1); }} />
    <IconButton label="Close" icon="close" onclick={() => (open = false)} />
  {/snippet}
</Dialog>

<style>
  .stage {
    position: relative;
    display: grid;
    place-items: center;
    block-size: calc(100vh - var(--space-16) * 3);
    background: var(--surface-sunken);
    border-radius: var(--radius-md);
    overflow: hidden;
  }
  .stage img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .placeholder {
    filter: blur(var(--space-2));
  }
  .unavailable {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  :global(.nav[aria-disabled="true"]) {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  .badge {
    position: absolute;
    inset-block-end: var(--space-3);
    inset-inline-start: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--ink);
    background: var(--surface-raised);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
</style>
