<script lang="ts">
  import type { Snippet } from "svelte";
  import type { TriggerProps } from "./types.ts";

  let {
    text,
    trigger,
  }: {
    /** A short description; never the control's only name. */
    text: string;
    trigger: Snippet<[TriggerProps]>;
  } = $props();

  const id = $props.id();
  /** Hover waits a moment so the pointer can pass over; focus shows at once. */
  const HOVER_DELAY_MS = 500;
  let tip: HTMLElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;

  function show(): void {
    clearTimeout(timer);
    if (tip && !tip.matches(":popover-open")) tip.showPopover();
  }

  function hide(): void {
    clearTimeout(timer);
    if (tip?.matches(":popover-open")) tip.hidePopover();
  }

  /** Leaves time to move the pointer onto the tooltip (WCAG 1.4.13). */
  function hideSoon(): void {
    clearTimeout(timer);
    timer = setTimeout(hide, 100);
  }

  $effect(() => {
    const onkeydown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") hide();
    };
    document.addEventListener("keydown", onkeydown);
    return () => {
      document.removeEventListener("keydown", onkeydown);
      hide();
    };
  });
</script>

{@render trigger({
  "aria-describedby": `${id}-tip`,
  style: `anchor-name: --${id}`,
  onfocus: show,
  onblur: hide,
  onpointerenter: () => {
    clearTimeout(timer);
    timer = setTimeout(show, HOVER_DELAY_MS);
  },
  onpointerleave: hideSoon,
})}
<div
  bind:this={tip}
  id="{id}-tip"
  class="tooltip"
  popover="manual"
  role="tooltip"
  style:position-anchor="--{id}"
  onpointerenter={() => {
    clearTimeout(timer);
  }}
  onpointerleave={hideSoon}
>
  {text}
</div>

<style>
  .tooltip {
    inset: auto;
    top: anchor(bottom);
    left: anchor(center);
    translate: -50% 0;
    position-try-fallbacks: flip-block;
    max-width: 18rem;
    margin: var(--space-1) 0;
    padding: var(--space-1) var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: var(--ink);
    color: var(--surface);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
