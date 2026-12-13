<script lang="ts">
  import { onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import { listAlbumAssets } from "./albums.ts";
  import PhotoTile from "./PhotoTile.svelte";
  import { gridGeometry, tileId, type TimelineAsset } from "./timeline.ts";

  /**
   * The photos of one album, as the server lists them (it leaves the caller's hidden photos and a
   * still's paired clip out; nothing is filtered or counted here). The screen is made for one
   * album: another album is another screen, so an answer for the one left has nowhere to go.
   */
  let {
    api,
    signal,
    id,
    onannounce,
    onallshown,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    id: string;
    onannounce: (message: string) => void;
    /** The last page arrived while "Show more photos" held focus, which went with the button. */
    onallshown: () => void;
  } = $props();

  let items: readonly TimelineAsset[] = $state([]);
  let nextCursor: string | null = $state(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);
  let moreArea: HTMLElement | undefined = $state();
  let box: HTMLElement | undefined = $state();
  let active = $state(0);
  let width = $state(0);
  let baseRow = $state(192);
  let touchTarget = $state(44);
  const failed = new SvelteSet<string>();

  const controller = new AbortController();
  const stop = () => {
    controller.abort();
  };
  onMount(() => {
    signal.addEventListener("abort", stop);
    const token = (name: string): number | null => {
      const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
      return Number.isFinite(value) && value > 0 ? value : null;
    };
    baseRow = (token("--space-16") ?? 64) * 3;
    touchTarget = token("--touch-target") ?? 44;
    void load();
    return () => {
      signal.removeEventListener("abort", stop);
      stop();
    };
  });

  $effect(() => {
    const node = box;
    if (!node) return;
    const measure = () => {
      if (node.clientWidth > 0) width = node.clientWidth;
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(node);
    return () => {
      observer?.disconnect();
    };
  });

  const geometry = $derived(gridGeometry(width || 960, baseRow, touchTarget));
  const activeAsset = $derived(items[active]);
  const columns = $derived(geometry.columns);
  const rowHeight = $derived(geometry.rowHeight);

  /** A failure without a problem of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown, title: string): ProblemError =>
    error instanceof ProblemError && error.type !== "about:blank"
      ? error
      : new ProblemError(
          {
            type: "urn:stube:problem:internal",
            title: error instanceof ProblemError ? error.title : title,
            status: error instanceof ProblemError ? error.status : 500,
          },
          new Response(null, { status: 500 }),
        );

  async function load(): Promise<void> {
    status = "loading";
    problem = null;
    try {
      const first = await listAlbumAssets(api, id, null, controller.signal);
      items = first.items;
      nextCursor = first.nextCursor;
      active = 0;
      status = "ready";
    } catch (error) {
      if (controller.signal.aborted) return;
      problem = asProblem(error, "The photos could not be loaded");
      status = "error";
    }
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    more = "loading";
    moreProblem = null;
    try {
      const next = await listAlbumAssets(api, id, nextCursor, controller.signal);
      const holdsFocus = moreArea?.contains(document.activeElement) ?? false;
      // A page can repeat a photo that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      items = [...items, ...next.items.filter((item) => !shown.has(item.id))];
      nextCursor = next.nextCursor;
      more = "idle";
      if (holdsFocus && next.nextCursor === null) {
        await tick();
        if (controller.signal.aborted) return;
        onallshown();
        onannounce("All photos shown");
      }
    } catch (error) {
      if (controller.signal.aborted) return;
      moreProblem = asProblem(error, "More photos could not be loaded");
      more = "error";
      onannounce("Couldn't load more photos");
    }
  }

  async function moveTo(index: number): Promise<void> {
    active = Math.max(0, Math.min(items.length - 1, index));
    await tick();
    const asset = items[active];
    const node = asset ? document.getElementById(tileId(asset)) : null;
    // A scroller that cannot scroll a tile into view (a test document) has nothing to do.
    if (node && "scrollIntoView" in node) node.scrollIntoView({ block: "nearest" });
  }

  function onKeydown(event: KeyboardEvent): void {
    const target: Record<string, number> = {
      ArrowRight: active + 1,
      ArrowLeft: active - 1,
      ArrowDown: active + columns,
      ArrowUp: active - columns,
      Home: 0,
      End: items.length - 1,
    };
    const index = target[event.key];
    if (index === undefined) return;
    event.preventDefault();
    void moveTo(index);
  }

  function onClick(event: MouseEvent): void {
    const tile = (event.target as Element).closest("[role=option]");
    const index = items.findIndex((asset) => tileId(asset) === tile?.id);
    if (index >= 0) active = index;
  }
</script>

<div class="photos" aria-busy={status === "loading" || undefined}>
  {#if status === "loading"}
    <div class="state"><Spinner label="Loading photos" /></div>
  {:else if status === "error" && problem}
    <div class="state"><ProblemView {problem} onretry={load} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState icon="photos" title="No photos in this album yet" description="Photos added to it show up here." />
    </div>
  {:else}
    <div
      bind:this={box}
      class="grid"
      role="listbox"
      aria-label="Photos in this album"
      aria-activedescendant={activeAsset ? tileId(activeAsset) : undefined}
      tabindex="0"
      style:height="{Math.ceil(items.length / columns) * rowHeight}px"
      onkeydown={onKeydown}
      onclick={onClick}
    >
      {#each items as asset, index (asset.id)}
        <PhotoTile
          {asset}
          {api}
          {failed}
          top={Math.floor(index / columns) * rowHeight}
          left={((index % columns) * 100) / columns}
          width={100 / columns}
          height={rowHeight}
          active={index === active}
        />
      {/each}
    </div>
    {#if more === "error" && moreProblem}
      <p class="more-problem">{moreProblem.title}</p>
    {/if}
    {#if nextCursor !== null}
      <div class="more" bind:this={moreArea}>
        <Button loading={more === "loading"} onclick={showMore}>Show more photos</Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .photos {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .state {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .grid {
    position: relative;
    outline: none;
  }
  .more {
    display: flex;
    justify-content: center;
  }
  .more-problem {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
