<script lang="ts">
  /**
   * A short description on hover and keyboard focus. What is drawn loads on first use, since
   * everything exported from `@stube/ui` is part of the shell's initial load (design D18).
   */
  import type { Snippet } from "svelte";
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
  /** Leaves time to move the pointer onto the tooltip (WCAG 1.4.13). */
  const leave = (): void => {
    set(false, 100);
  };
</script>

{@render trigger({
  "aria-describedby": named ? undefined : `${id}-tip`,
  style: `anchor-name: --${id}`,
  onfocus: (event) => {
    // A tap or click focuses too; only the keyboard needs to be told where it is.
    if (event.currentTarget.matches(":focus-visible")) set(true);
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
  {#await import("./TooltipBody.svelte") then { default: Body }}
    <Body
      {text}
      anchor="--{id}"
      onhide={hide}
      onenter={() => {
        set(true);
      }}
      onleave={leave}
    />
  {:catch}<!-- Without it, the control still has its name. -->{/await}
{/if}
