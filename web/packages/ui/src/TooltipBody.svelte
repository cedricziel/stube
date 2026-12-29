<script lang="ts">
  let {
    text,
    anchor,
    onhide,
    onenter,
    onleave,
  }: {
    text: string;
    anchor: string;
    onhide: () => void;
    onenter: () => void;
    onleave: () => void;
  } = $props();
</script>

<svelte:document
  onkeydown={({ key }) => {
    if (key === "Escape") onhide();
  }}
/>
<!-- The control's name or description says it already, so a screen reader does not hear it twice. -->
<div
  class="tooltip"
  popover="manual"
  aria-hidden="true"
  style:position-anchor={anchor}
  onpointerenter={onenter}
  onpointerleave={onleave}
  {@attach (tip: HTMLElement) => {
    // jsdom has no popovers.
    if ("popover" in tip) tip.showPopover();
  }}
>
  {text}
</div>

<style>
  .tooltip {
    inset: auto;
    /* Centred on the control, and moved in from the edge of the window. */
    position-area: bottom;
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
