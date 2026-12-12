<script module lang="ts">
  function duration(ms: number): string {
    const seconds = Math.round(ms / 1000);
    return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
  }
</script>

<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { ProblemError, type ApiAccess } from "@stube/sdk";
  import { Dialog, Icon, IconButton, Spinner } from "@stube/ui";
  import { detailRows, fetchAsset, type AssetDetails } from "./asset.ts";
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
    refresh = 0,
    onclose,
  }: {
    open?: boolean;
    /** The asset shown; arrows move it through `items`. */
    assetId?: string | null;
    /** The loaded assets in timeline order. */
    items: readonly TimelineAsset[];
    api: ApiAccess;
    /** Changes whenever the timeline revalidates; the open panel then reads its asset again. */
    refresh?: number;
    onclose?: () => void;
  } = $props();

  const failed = new SvelteSet<string>();
  const panelId = $props.id();
  let infoOpen = $state(false);
  /** The read for one asset; the panel shows it only while `id` is the asset on screen. */
  let details = $state<{ id: string; value: AssetDetails } | null>(null);
  let problem = $state<{ id: string; error: unknown } | null>(null);
  const index = $derived(items.findIndex((item) => item.id === assetId));
  const asset = $derived(items[index]);

  function move(delta: number): void {
    const next = items[index + delta];
    if (next) assetId = next.id;
  }

  $effect(() => {
    if (open && !asset) open = false;
  });

  /** What the open panel reads; a new `refresh` makes it a new read of the same asset. */
  const wanted = $derived(open && infoOpen && asset ? { id: asset.id, refresh } : undefined);
  let loadedFor: string | undefined;
  $effect(() => {
    const id = wanted?.id;
    if (id !== loadedFor) {
      details = null;
      problem = null;
      loadedFor = id;
    }
    if (!id) return;
    const controller = new AbortController();
    fetchAsset(api, { id }, controller.signal).then(
      (value) => {
        if (controller.signal.aborted) return;
        details = { id, value };
        problem = null;
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        problem = { id, error };
        details = null;
      },
    );
    return () => {
      controller.abort();
    };
  });

  const shownDetails = $derived(details?.id === asset?.id ? details?.value : undefined);
  const shownProblem = $derived(problem?.id === asset?.id ? problem?.error : undefined);
  const loading = $derived(infoOpen && !shownDetails && !shownProblem);
  const unavailable = $derived(
    shownProblem instanceof ProblemError && shownProblem.status === 404
      ? "Details are no longer available"
      : shownProblem instanceof ProblemError
        ? shownProblem.title
        : "The details could not be loaded",
  );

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
    <div class="viewer" class:withInfo={infoOpen}>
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
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <aside id={panelId} class="info" aria-label="Details" aria-busy={loading} hidden={!infoOpen} tabindex="0">
        {#if loading}
          <Spinner label="Loading details" />
        {:else if shownProblem}
          <p class="problem">{unavailable}</p>
        {:else if shownDetails}
          <dl>
            {#each detailRows(shownDetails) as [term, value] (term)}
              <dt>{term}</dt>
              <dd>{value}</dd>
            {/each}
          </dl>
        {/if}
      </aside>
    </div>
  {/if}
  {#snippet actions()}
    <IconButton
      label="Info"
      icon="info"
      aria-expanded={infoOpen}
      aria-controls={panelId}
      onclick={() => (infoOpen = !infoOpen)}
    />
    <IconButton class="nav" label="Previous photo" icon="chevron-left" aria-disabled={index <= 0} onclick={() => { move(-1); }} />
    <IconButton class="nav" label="Next photo" icon="chevron-right" aria-disabled={index >= items.length - 1} onclick={() => { move(1); }} />
    <IconButton label="Close" icon="close" onclick={() => (open = false)} />
  {/snippet}
</Dialog>

<style>
  .viewer {
    display: grid;
    gap: var(--space-3);
  }
  .viewer.withInfo {
    grid-template-columns: 1fr calc(var(--space-16) * 5);
  }
  .info {
    min-inline-size: 0;
    max-block-size: calc(100vh - var(--space-16) * 3);
    overflow: auto;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    color: var(--ink);
    font: var(--type-body);
  }
  .info:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }
  dt {
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  dd {
    margin: 0;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }
  .problem {
    margin: 0;
    color: var(--ink-muted);
  }
  @media (max-width: 720px) {
    .viewer.withInfo {
      grid-template-columns: 1fr;
    }
    .viewer.withInfo .stage {
      block-size: calc((100vh - var(--space-16) * 3) / 2);
    }
    .info {
      max-block-size: calc((100vh - var(--space-16) * 3) / 2 - var(--space-3));
    }
  }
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
