<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WindowEntry, Windows } from "../context/windows.ts";
  import * as wm from "../wm/index.ts";
  import WindowFrame from "./WindowFrame.svelte";

  let {
    windows,
    content,
    label = "Desktop",
  }: {
    windows: Windows;
    /** A window's body, usually its module's view. */
    content: Snippet<[WindowEntry]>;
    label?: string;
  } = $props();

  let preview: wm.Rect | null = $state.raw(null);
  let area: HTMLElement;

  // Viewport and dock changes re-clamp every window (design D7).
  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      windows.update((d) => wm.setArea(d, { width, height }));
    });
    observer.observe(area);
    return () => {
      observer.disconnect();
    };
  });

  const desktop = $derived(windows.desktop);
  const top = $derived(wm.focused(desktop)?.id);
  /**
   * Each window takes two layers, the top one the highest, so the snap preview fits between the
   * dragged window and the one below it.
   */
  const layers = $derived(
    new Map(
      desktop.windows.map((w, i) => [w.id, 2 * (desktop.windows.length - i)]),
    ),
  );
  const states = $derived(new Map(desktop.windows.map((w) => [w.id, w])));
  const areaBox = (): DOMRect => area.getBoundingClientRect();
  const showPreview = (rect: wm.Rect | null): void => {
    preview = rect;
  };
</script>

<main class="desktop" aria-label={label} bind:this={area}>
  <!-- Windows render in the order they opened, so focusing one never moves a module's DOM. -->
  {#each windows.entries() as entry (entry.id)}
    {@const state = states.get(entry.id)}
    {#if state}
      <WindowFrame
        {windows}
        {state}
        {entry}
        focused={entry.id === top}
        layer={layers.get(entry.id) ?? 0}
        area={areaBox}
        onpreview={showPreview}
      >
        {@render content(entry)}
      </WindowFrame>
    {/if}
  {/each}
  {#if preview}
    <div
      class="snap-preview"
      aria-hidden="true"
      style:left="{preview.x}px"
      style:top="{preview.y}px"
      style:width="{preview.width}px"
      style:height="{preview.height}px"
      style:z-index="calc(var(--layer-window) + {2 * desktop.windows.length -
        1})"
    ></div>
  {/if}
</main>

<style>
  .desktop {
    position: absolute;
    inset: 0;
    overflow: hidden;
    background: var(--desktop);
  }

  .snap-preview {
    position: absolute;
    border-radius: var(--radius-lg);
    background: var(--snap-preview);
    pointer-events: none;
  }
</style>
