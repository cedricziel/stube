<script lang="ts">
  import type { Snippet } from "svelte";
  import { tick } from "svelte";
  import {
    focusedElement,
    focusMovesNext,
    moveFocus,
    tabbable,
    trapTab,
  } from "./focus.ts";
  import { layerHook } from "./layer-hook.ts";
  import { zoomedIn } from "./zoom.ts";

  let {
    open = $bindable(false),
    title,
    description,
    children,
    actions,
    tools,
    corner,
    onclose,
    fullscreen = false,
    fill = false,
    tone = "surface",
    placement = "center",
    variant = "plain",
    locked = false,
  }: {
    open?: boolean;
    title: string;
    description?: string | undefined;
    children?: Snippet;
    /** The buttons at the bottom; the primary one last. */
    actions?: Snippet | undefined;
    /**
     * Icon buttons on the title's line, before `corner`. They get the width the title leaves, which
     * is at least half of the line, and come before the content in the tab order.
     */
    tools?: Snippet | undefined;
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
    /**
     * `media`: a picture or a video on the dark ground, with light words and buttons around it in
     * either theme. The content keeps the page's theme and its dark or light words; give
     * `data-theme="dark"` and `color: var(--ink)` to what lies on the ground.
     */
    tone?: "surface" | "media";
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
  const around = $derived(tone === "media" ? "dark" : undefined);
  let dialog: HTMLDialogElement | undefined = $state();
  let cornerBox: HTMLElement | undefined = $state();
  let opener: Element | null = null;
  /** Shown, and not yet heard of as closed. */
  let shown = false;
  let release: (() => void) | undefined;

  $effect(() => {
    const node = dialog;
    if (!node) return;
    if (open && !node.open) {
      opener = focusedElement();
      moveFocus(() => {
        node.showModal();
      });
      shown = true;
      release = layerHook.open?.(() => {
        if (locked) return false;
        shut();
        return true;
      });
      const all = tabbable(node);
      // Not a corner control: Enter pressed once too often would close what was just opened.
      const first = all.find((el) => !cornerBox?.contains(el)) ?? all[0];
      moveFocus(() => {
        (first ?? node).focus();
      });
      // The focus scrolls a tall dialog to its buttons, past what they are about.
      node.scrollTop = 0;
    } else if (!open && node.open) {
      shut();
    }
  });

  /** The browser gives the focus back to the opener meanwhile, where nobody went by themselves. */
  function shut(): void {
    moveFocus(() => dialog?.close());
  }

  /**
   * A phone held sideways shows less than this above its keyboard. The dialog has `data-low` then,
   * so that its content gives up room as well.
   */
  const LOW = 260;
  /** What a phone opens its keyboard for. */
  const WRITTEN = "input, textarea, [contenteditable='true']";
  let low = $state(false);

  /**
   * Safari lays the keyboard of a phone over the page, and may move the part that is seen. The
   * dialog keeps to that part, so its buttons stay in view while somebody types.
   */
  $effect(() => {
    const seen = window.visualViewport;
    if (!open || !dialog || !seen) return;
    const { style } = dialog;
    let covered = 0;
    const fit = (): void => {
      if (zoomedIn(seen)) return;
      const all = document.documentElement.clientHeight;
      covered = Math.max(0, Math.round(all - seen.height));
      const above = Math.min(covered, Math.max(0, Math.round(seen.offsetTop)));
      style.setProperty("--above", `${String(above)}px`);
      style.setProperty("--below", `${String(covered - above)}px`);
      low = covered > 0 && seen.height < LOW;
    };
    // Less is seen of the dialog, and it has to be the field that somebody is about to fill in.
    const resized = (): void => {
      const before = covered;
      fit();
      const opened = covered > before;
      void tick().then(() => {
        const focused = dialog?.querySelector(":focus");
        if (low || (opened && focused?.matches(WRITTEN)))
          focused?.scrollIntoView({ block: "nearest" });
      });
    };
    const over = new AbortController();
    seen.addEventListener("resize", resized, over);
    seen.addEventListener("scroll", fit, over);
    // The keyboard may be open already, from the dialog before this one.
    resized();
    return () => {
      over.abort();
    };
  });

  // The browser closes a dialog at once and sends `close` a task later. A click in between could
  // ask for the dialog again, which the late event would undo, so the attribute says it first.
  $effect(() => {
    if (!dialog) return;
    const watch = new MutationObserver(closed);
    watch.observe(dialog, { attributeFilter: ["open"] });
    return () => {
      watch.disconnect();
    };
  });

  // Removing an open dialog fires no `close` event.
  $effect(() => () => {
    if (shown) finish();
  });

  function closed(): void {
    if (shown && !dialog?.open) finish();
  }

  function finish(): void {
    shown = false;
    release?.();
    release = undefined;
    open = false;
    const back = opener;
    opener = null;
    moveFocus(() => {
      if (back instanceof HTMLElement) back.focus();
    });
    onclose?.();
  }
</script>

<dialog
  bind:this={dialog}
  class={[
    "dialog",
    {
      fullscreen,
      low,
      fill: fullscreen && fill,
      bottom: placement === "bottom",
      panel: variant === "panel",
      media: tone === "media",
    },
  ]}
  data-low={low ? "" : undefined}
  aria-labelledby="{id}-title"
  aria-describedby={description === undefined ? undefined : `${id}-description`}
  tabindex="-1"
  onclose={closed}
  oncancel={(event) => {
    if (locked) event.preventDefault();
    // Unless somebody else stops it, the browser closes the dialog next and moves the focus.
    else focusMovesNext();
  }}
  onkeydown={(event) => {
    // A browser may let a repeated Escape through `cancel`, but not past its key.
    if (locked && event.key === "Escape") event.preventDefault();
    if (dialog) trapTab(dialog, event);
  }}
>
  {#if open}
    <div class="head" data-theme={around}>
      <h2 id="{id}-title" class="title">{title}</h2>
      {#if tools}<div class="tools">{@render tools()}</div>{/if}
      {#if corner}<div bind:this={cornerBox} class="corner">
          {@render corner()}
        </div>{/if}
    </div>
    {#if description !== undefined}
      <p id="{id}-description" class="description" data-theme={around}>
        {description}
      </p>
    {/if}
    {#if children}
      <div class="body">{@render children()}</div>
    {/if}
    {#if actions}
      <div class="actions" data-theme={around}>{@render actions()}</div>
    {/if}
  {/if}
</dialog>

<style>
  .dialog {
    box-sizing: border-box;
    /* The part of the window that is seen: a keyboard may cover the rest. */
    --seen: calc(100% - var(--above, 0px) - var(--below, 0px));
    inset-block: var(--above, 0px) var(--below, 0px);
    width: min(32rem, calc(100vw - var(--space-8)));
    /* A browser's own limit grows with the text and takes the room from it. */
    max-width: calc(100% - var(--space-8) - var(--space-1));
    max-height: calc(var(--seen) - var(--space-8));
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
    height: var(--seen);
    max-height: none;
    margin: 0;
    border: 0;
    border-radius: 0;
  }
  .dialog.media {
    background: var(--media);
    color: var(--on-media);
  }
  .dialog.media > .body {
    color: var(--ink);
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
    /* Content that needs more scrolls here, not under the buttons. The padding is room for a focus ring. */
    overflow-y: auto;
    margin: calc(-1 * var(--space-1));
    padding: var(--space-1);
  }
  /* Along the bottom edge, square where it meets the edge and at most 44rem wide. */
  .dialog.bottom {
    width: min(44rem, 100vw);
    max-height: min(80vh, 40rem, var(--seen));
    margin: auto auto 0;
    border-bottom-right-radius: 0;
    border-bottom-left-radius: 0;
  }
  .dialog.panel {
    width: min(46rem, calc(100vw - var(--space-8)));
    max-height: calc(var(--seen) - var(--space-16) * 2);
    margin-block: var(--space-16) auto;
    padding: 0;
  }
  /* Every line counts here, so the dialog fills what is seen and scrolls. */
  .dialog.low {
    max-height: var(--seen);
    margin-block: auto;
    padding-block: var(--space-1);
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
  .tools {
    flex: 1 1 0;
    min-inline-size: 50%;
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
  .description,
  .body {
    overflow-wrap: break-word;
  }
  /* With large text a very long word is wider than a phone. It breaks between syllables. */
  @supports (hyphenate-limit-chars: 16) {
    .description,
    .body > :global(p) {
      hyphens: auto;
      hyphenate-limit-chars: 16 4 4;
    }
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
