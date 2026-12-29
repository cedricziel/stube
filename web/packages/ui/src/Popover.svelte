<script lang="ts">
  import type { Snippet } from "svelte";
  import { moveFocus, tabbable } from "./focus.ts";
  import type { TriggerProps } from "./types.ts";

  let {
    title,
    trigger,
    children,
  }: {
    /** Names the popover; shown as its heading. */
    title: string;
    /** The button that toggles the popover; spread `props` on it. */
    trigger: Snippet<[TriggerProps]>;
    children: Snippet;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let popover: HTMLElement | undefined = $state();

  /** The browser finds no way back to a trigger in a shadow root, where an app is. */
  function onkeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.defaultPrevented || !popover) return;
    event.preventDefault();
    const tree = popover.getRootNode() as Document | ShadowRoot;
    const opener = tree.querySelector<HTMLElement>(
      `[popovertarget="${popover.id}"]`,
    );
    moveFocus(() => {
      popover?.hidePopover();
      opener?.focus();
    });
  }
</script>

{@render trigger({
  popovertarget: `${id}-popover`,
  "aria-expanded": open,
  "aria-controls": `${id}-popover`,
  style: `anchor-name: --${id}`,
})}
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div
  bind:this={popover}
  id="{id}-popover"
  class="popover"
  popover="auto"
  role="dialog"
  aria-labelledby="{id}-title"
  style:position-anchor="--{id}"
  ontoggle={(event) => {
    open = event.newState === "open";
    const [first] = open ? tabbable(event.currentTarget) : [];
    moveFocus(() => first?.focus());
  }}
  {onkeydown}
>
  <p id="{id}-title" class="title">{title}</p>
  {@render children()}
</div>

<style>
  .popover {
    inset: auto;
    top: anchor(bottom);
    left: anchor(left);
    /* Both flips together for a trigger in a corner, where one flip alone still overflows. */
    position-try-fallbacks:
      flip-block,
      flip-inline,
      flip-block flip-inline;
    max-width: 22rem;
    margin: var(--space-1) 0;
    padding: var(--space-4);
    border: 1px solid var(--edge);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    color: var(--ink);
    box-shadow: var(--shadow-overlay);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  /* On a phone neither side of the trigger has room: span the viewport, still next to it. */
  @media (max-width: 30rem) {
    .popover {
      inset-inline: var(--space-2);
      max-width: none;
    }
  }
  .title {
    margin: 0 0 var(--space-2);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
</style>
