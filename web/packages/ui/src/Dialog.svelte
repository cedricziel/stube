<script lang="ts">
  import type { Snippet } from "svelte";
  import { tabbable, trapTab } from "./focus.ts";

  let {
    open = $bindable(false),
    title,
    description,
    children,
    actions,
    onclose,
    fullscreen = false,
    placement = "center",
  }: {
    open?: boolean;
    title: string;
    description?: string | undefined;
    children?: Snippet;
    /** The buttons at the bottom; the primary one last. */
    actions?: Snippet;
    /** Called after the dialog closes, however it closed. */
    onclose?: (() => void) | undefined;
    /** Fills the viewport, as a page on a phone. */
    fullscreen?: boolean;
    /** Centred, or along the bottom edge the way a phone's action sheet sits. */
    placement?: "center" | "bottom";
  } = $props();

  const id = $props.id();
  let dialog: HTMLDialogElement | undefined = $state();
  let opener: Element | null = null;

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      opener = document.activeElement;
      dialog.showModal();
      (tabbable(dialog)[0] ?? dialog).focus();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  });

  // Removing an open dialog fires no `close` event.
  $effect(() => () => {
    if (opener) closed();
  });

  function closed(): void {
    open = false;
    if (opener instanceof HTMLElement) opener.focus();
    opener = null;
    onclose?.();
  }
</script>

<dialog
  bind:this={dialog}
  class="dialog"
  class:fullscreen
  class:bottom={placement === "bottom"}
  aria-labelledby="{id}-title"
  aria-describedby={description === undefined ? undefined : `${id}-description`}
  tabindex="-1"
  onclose={closed}
  onkeydown={(event) => {
    if (dialog) trapTab(dialog, event);
  }}
>
  {#if open}
    <h2 id="{id}-title" class="title">{title}</h2>
    {#if description !== undefined}
      <p id="{id}-description" class="description">{description}</p>
    {/if}
    {#if children}
      <div class="body">{@render children()}</div>
    {/if}
    {#if actions}
      <div class="actions">{@render actions()}</div>
    {/if}
  {/if}
</dialog>

<style>
  .dialog {
    width: min(32rem, calc(100vw - var(--space-8)));
    max-height: calc(100vh - var(--space-8));
    padding: var(--space-6);
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    color: var(--ink);
    box-shadow: var(--shadow-overlay);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .dialog.fullscreen {
    box-sizing: border-box;
    width: 100%;
    max-width: none;
    height: 100%;
    max-height: none;
    margin: 0;
    border: 0;
    border-radius: 0;
  }
  /* Along the bottom edge, square where it meets the edge and at most 44rem wide. */
  .dialog.bottom {
    box-sizing: border-box;
    width: min(44rem, 100vw);
    max-height: min(80vh, 40rem);
    margin: auto auto 0;
    border-bottom-right-radius: 0;
    border-bottom-left-radius: 0;
  }
  .dialog::backdrop {
    background: var(--scrim);
  }
  .dialog:focus-visible {
    outline: none;
  }
  .title {
    margin: 0 0 var(--space-2);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .description {
    margin: 0 0 var(--space-4);
    color: var(--ink-muted);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-6);
  }
  .dialog[open] {
    animation: enter var(--duration-base) var(--easing-enter);
  }
  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(var(--space-2));
    }
  }
  :global([data-motion="reduce"]) .dialog[open] {
    animation: fade var(--duration-fast) var(--easing-standard);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
</style>
