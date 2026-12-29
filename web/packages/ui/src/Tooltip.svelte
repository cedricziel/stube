<script lang="ts">
  /**
   * A short description on hover and keyboard focus. Nothing of it loads later: an app's window
   * copies the page's stylesheets when it mounts, and one that arrives afterwards never reaches it.
   */
  import type { Snippet } from "svelte";
  import { focusIsMoved } from "./focus.ts";
  import type { TriggerProps } from "./types.ts";

  let {
    text,
    trigger,
    named = false,
  }: {
    /** A short description; never the control's only name. */
    text: string;
    trigger: Snippet<[TriggerProps]>;
    /** The control's accessible name says it already. */
    named?: boolean;
  } = $props();

  const id = $props.id();
  /** Hover waits a moment so the pointer can pass over; focus shows at once. */
  const HOVER_DELAY_MS = 500;
  let open = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function set(next: boolean, delay = 0): void {
    clearTimeout(timer);
    timer = setTimeout(() => (open = next), delay);
  }
  const hide = (): void => {
    set(false);
  };
  function show(tip: HTMLElement): () => void {
    // jsdom has no popovers.
    if ("popover" in tip) tip.showPopover();
    const onkeydown = ({ key }: KeyboardEvent): void => {
      if (key === "Escape") hide();
    };
    document.addEventListener("keydown", onkeydown);
    return () => {
      document.removeEventListener("keydown", onkeydown);
    };
  }
  /** Leaves time to move the pointer onto the tooltip (WCAG 1.4.13). */
  const leave = (): void => {
    set(false, 100);
  };
</script>

{@render trigger({
  "aria-describedby": named ? undefined : `${id}-tip`,
  style: `anchor-name: --${id}`,
  onfocus: (event) => {
    // A tap or click focuses too; only the keyboard needs to be told where it is. And only when
    // somebody went there: a dialog that opens puts the focus on its first control by itself.
    if (!focusIsMoved() && event.currentTarget.matches(":focus-visible"))
      set(true);
  },
  onblur: hide,
  onpointerdown: hide,
  onpointerenter: (event) => {
    if (event.pointerType !== "touch") set(true, HOVER_DELAY_MS);
  },
  onpointerleave: leave,
})}
{#if !named}<span id="{id}-tip" hidden>{text}</span>{/if}
{#if open}
  <!-- The control's name or description says it already, so a screen reader does not hear it twice. -->
  <div
    class="tooltip"
    popover="manual"
    aria-hidden="true"
    style:position-anchor="--{id}"
    onpointerenter={() => {
      set(true);
    }}
    onpointerleave={leave}
    {@attach show}
  >
    {text}
  </div>
{/if}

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
