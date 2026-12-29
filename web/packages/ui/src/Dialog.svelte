<script lang="ts">
  import type { Snippet } from "svelte";
  import { tabbable, trapTab } from "./focus.ts";
  import { layerHook } from "./layer-hook.ts";

  let {
    open = $bindable(false),
    title,
    description,
    children,
    actions,
    corner,
    onclose,
    fullscreen = false,
    fill = false,
    placement = "center",
    variant = "plain",
    locked = false,
  }: {
    open?: boolean;
    title: string;
    description?: string | undefined;
    children?: Snippet;
    /** The buttons at the bottom; the primary one last. */
    actions?: Snippet;
    /**
     * A control at the end of the title's row, such as Close: in view however long the content is.
     * The first in the tab order, but not what the dialog focuses when it opens.
     */
    corner?: Snippet;
    /** Called after the dialog closes, however it closed. */
    onclose?: (() => void) | undefined;
    /** Fills the viewport, as a page on a phone. */
    fullscreen?: boolean;
    /** With `fullscreen`: the content takes the height the title and the buttons leave, and no more. */
    fill?: boolean;
    /** Centred, or along the bottom edge the way a phone's action sheet sits. */
    placement?: "center" | "bottom";
    /**
     * `panel`: wide, high on the screen and edge to edge, for content that names itself, such
     * as a search. The title stays as the accessible name only.
     */
    variant?: "plain" | "panel";
    /** Neither Escape nor Back closes it, while a request runs whose answer would be lost. Bound it. */
    locked?: boolean;
  } = $props();

  const id = $props.id();
  let dialog: HTMLDialogElement | undefined = $state();
  let cornerBox: HTMLElement | undefined = $state();
  let opener: Element | null = null;
  let release: (() => void) | undefined;

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      opener = document.activeElement;
      dialog.showModal();
      release = layerHook.open?.(() => {
        if (locked) return false;
        dialog?.close();
        return true;
      });
      const all = tabbable(dialog);
      // Not a corner control: Enter pressed once too often would close what was just opened.
      const first = all.find((el) => !cornerBox?.contains(el)) ?? all[0];
      (first ?? dialog).focus();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  });

  // Removing an open dialog fires no `close` event.
  $effect(() => () => {
    if (opener) closed();
  });

  function closed(): void {
    release?.();
    release = undefined;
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
  class:fill={fullscreen && fill}
  class:bottom={placement === "bottom"}
  class:panel={variant === "panel"}
  aria-labelledby="{id}-title"
  aria-describedby={description === undefined ? undefined : `${id}-description`}
  tabindex="-1"
  onclose={closed}
  oncancel={(event) => {
    if (locked) event.preventDefault();
  }}
  onkeydown={(event) => {
    // A browser may let a repeated Escape through `cancel`, but not past its key.
    if (locked && event.key === "Escape") event.preventDefault();
    if (dialog) trapTab(dialog, event);
  }}
>
  {#if open}
    <div class="head">
      <h2 id="{id}-title" class="title">{title}</h2>
      {#if corner}<div bind:this={cornerBox} class="corner">
          {@render corner()}
        </div>{/if}
    </div>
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
    box-sizing: border-box;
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
    width: 100%;
    max-width: none;
    height: 100%;
    max-height: none;
    margin: 0;
    border: 0;
    border-radius: 0;
  }
  .dialog.fill[open] {
    display: flex;
    flex-direction: column;
  }
  /* On a screen too low for even this much, the dialog scrolls. */
  .dialog.fill > .body {
    display: grid;
    flex: 1;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
    min-block-size: calc(var(--space-16) * 2);
  }
  /* Along the bottom edge, square where it meets the edge and at most 44rem wide. */
  .dialog.bottom {
    width: min(44rem, 100vw);
    max-height: min(80vh, 40rem);
    margin: auto auto 0;
    border-bottom-right-radius: 0;
    border-bottom-left-radius: 0;
  }
  .dialog.panel {
    width: min(46rem, calc(100vw - var(--space-8)));
    max-height: calc(100vh - var(--space-16) * 2);
    margin-block: var(--space-16) auto;
    padding: 0;
  }
  .dialog.panel.fullscreen {
    width: 100%;
    max-height: none;
    margin: 0;
  }
  .panel > .head > .title {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .dialog::backdrop {
    background: var(--scrim);
  }
  .dialog:focus-visible {
    outline: none;
  }
  .head {
    display: flex;
    gap: var(--space-2);
    align-items: flex-start;
    justify-content: space-between;
  }
  .corner {
    flex: none;
  }
  .title {
    min-inline-size: 0;
    overflow-wrap: anywhere;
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
    flex-wrap: wrap;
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
