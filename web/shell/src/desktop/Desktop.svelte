<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import type { WindowEntry, Windows } from "../context/windows.ts";
  import * as wm from "../wm/index.ts";
  import WindowFrame from "./WindowFrame.svelte";
  import { announcement } from "./announce.ts";
  import { focusDock, focusWindow } from "../keys/regions.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    windows,
    content,
    empty,
    label = t.desktop.unnamed,
    compact = false,
  }: {
    windows: Windows;
    /** A window's body, usually its module's view. */
    content: Snippet<[WindowEntry]>;
    /** Shown while no window is open. */
    empty?: Snippet | undefined;
    label?: string;
    /** One app at a time, full screen (design D15). */
    compact?: boolean;
  } = $props();

  let preview: wm.Rect | null = $state.raw(null);
  let area: HTMLElement;

  // Viewport and dock changes re-clamp every window (design D7). A phone's screen does not,
  // so the layout comes back unchanged at desktop width.
  $effect(() => {
    const observer = new ResizeObserver(([entry]) => {
      if (!entry || compact) return;
      const { width, height } = entry.contentRect;
      windows.resizeArea({ width, height });
    });
    observer.observe(area);
    return () => {
      observer.disconnect();
    };
  });

  const desktop = $derived(windows.desktop);
  const top = $derived(windows.focusedEntry()?.id);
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
  // Announces window changes and moves keyboard focus to the window on top, or to the dock when
  // none is left (design D14). Titles outlive a closed window for its announcement.
  let message = $state("");
  let before = untrack(() => windows.desktop);
  let beforeTop = untrack(() => windows.focusedEntry()?.id);
  let titles = new Map<string, string>();
  $effect(() => {
    const after = desktop;
    const current = windows.entries().map((e) => [e.id, e.title] as const);
    const known = new Map([...titles, ...current]);
    const said = announcement(
      before,
      after,
      (id) => known.get(id) ?? t.desktop.app,
    );
    // A trailing no-break space on every other message changes the text, so a repeated
    // announcement is spoken again.
    if (said) message = said + (message.endsWith("\u00a0") ? "" : "\u00a0");
    const moved = beforeTop !== top;
    beforeTop = top;
    before = after;
    titles = new Map(current);
    if (moved)
      queueMicrotask(() => {
        followTop(top);
      });
  });

  /** Brings keyboard focus along when another window comes to the top. */
  function followTop(id: string | undefined): void {
    // A dialog, such as the launcher, decides where focus goes.
    if (document.querySelector("dialog[open]")) return;
    const active = document.activeElement;
    if (id) {
      const frame = area.querySelector(`[data-window="${CSS.escape(id)}"]`);
      if (!frame?.contains(active)) focusWindow(id);
    } else if (!active || active === document.body || area.contains(active)) {
      // Home, where it shows, else the dock.
      const heading = area.querySelector<HTMLElement>("[data-home-heading]");
      if (heading) heading.focus();
      else focusDock();
    }
  }
  const areaBox = (): DOMRect => area.getBoundingClientRect();
  const showPreview = (rect: wm.Rect | null): void => {
    preview = rect;
  };
</script>

<main class="desktop" aria-label={label} bind:this={area}>
  <!-- Home: no window is open, all are minimised, or a phone set them aside. -->
  {#if top === undefined}{@render empty?.()}{/if}
  <!-- Windows render in the order they opened, so focusing one never moves a module's DOM. -->
  {#each windows.entries() as entry (entry.id)}
    {const state = $derived(states.get(entry.id))}
    {#if state}
      <WindowFrame
        {windows}
        {state}
        {entry}
        focused={entry.id === top}
        {compact}
        layer={layers.get(entry.id) ?? 0}
        area={areaBox}
        onpreview={showPreview}
      >
        {@render content(entry)}
      </WindowFrame>
    {/if}
  {/each}
  <div class="visually-hidden" role="status">{message}</div>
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
  }

  .visually-hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .snap-preview {
    position: absolute;
    border-radius: var(--radius-lg);
    background: var(--snap-preview);
    pointer-events: none;
  }
</style>
