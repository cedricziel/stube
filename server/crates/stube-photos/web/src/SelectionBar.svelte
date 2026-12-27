<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { Button, IconButton, MenuButton, Toolbar } from "@stube/ui";

  export interface SelectionAction {
    readonly id: string;
    readonly label: string;
    readonly onselect: () => void;
    readonly loading?: boolean;
    readonly disabled?: boolean;
    /** The id of the words that say why it is disabled. */
    readonly describedby?: string | undefined;
    /** A main action: it stays in the bar until all others are in "More". */
    readonly keep?: boolean;
    /** Set for an action that is a state, such as a month that is all chosen. */
    readonly pressed?: "true" | "mixed" | "false";
  }

  /**
   * What stands in the toolbar's place while a selection is made. It keeps one line: the actions that
   * do not fit are in "More", the last one first and the main ones only after all others.
   */
  let {
    count,
    actions,
    onleave,
    download,
    extra,
    note,
  }: {
    count: number;
    actions: readonly SelectionAction[];
    onleave: () => void;
    /** Download, a main action that draws itself and so never goes into "More". */
    download?: Snippet<[boolean]> | undefined;
    /** What keeps its own keys, so it stands beside the toolbar rather than in it. */
    extra?: Snippet | undefined;
    /** What the last action did, for the eye: the page's status region has said it. */
    note?: string | undefined;
  } = $props();

  let row: HTMLElement | undefined = $state();
  /** How many actions are in "More". */
  let over = $state(0);
  let width = $state(0);
  let run = 0;
  /** The focus in the bar before its actions changed. */
  let held: Element | null = null;

  const cameLate = (): boolean => arrived;

  async function fit(): Promise<void> {
    const mine = ++run;
    fitting = true;
    arrived = false;
    over = 0;
    await tick();
    while (mine === run && over < actions.length && overflows()) {
      over += 1;
      await tick();
    }
    if (mine !== run) return;
    fitting = false;
    // Something came while the last steps were measured: measure all of it again.
    if (cameLate()) {
      await fit();
      return;
    }
    // The action that had the focus is in "More" now: that is where it went.
    if (held && !held.isConnected) row?.querySelector<HTMLElement>(".more button")?.focus();
  }

  /** The actions in the order they give up their place. */
  const leaving = $derived([
    ...actions.filter((action) => !action.keep).reverse(),
    ...actions.filter((action) => action.keep).reverse(),
  ]);
  const gone = $derived(new Set(leaving.slice(0, over).map((action) => action.id)));
  const shown = $derived(actions.filter((action) => !gone.has(action.id)));
  /** Download stands after the main actions. A button must not change sides, or it loses focus. */
  const main = $derived(shown.filter((action) => action.keep));
  const rest = $derived(shown.filter((action) => !action.keep));

  /** On a phone the count is a number, and Download and "More" are icons. */
  const compact = $derived(width > 0 && width < 496);

  let fitting = false;
  let arrived = false;
  const overflows = (): boolean => {
    const bar = row?.firstElementChild;
    return !!bar && bar.scrollWidth > bar.clientWidth;
  };

  const words = $derived(`${String(count)} ${actions.map((action) => action.label).join()}`);
  /** True once there is something to measure; reading it names what a new measure follows. */
  const changed = (): boolean => words !== "" && width >= 0;
  $effect.pre(() => {
    if (!changed()) return;
    untrack(() => {
      const root = row?.getRootNode() as Document | ShadowRoot | undefined;
      const active = root?.activeElement ?? null;
      held = active && row?.contains(active) ? active : null;
    });
  });
  $effect(() => {
    if (changed()) untrack(() => void fit());
  });

  // Download is fetched when first shown, so it can arrive during or after a measure.
  $effect(() => {
    const bar = row?.firstElementChild;
    if (!bar) return;
    const observer = new MutationObserver((records) => {
      // What measuring itself takes out and puts back says nothing new.
      const news = records.some((record) =>
        [...record.addedNodes].some(
          (node) => node instanceof Element && !node.hasAttribute("data-bar-action"),
        ),
      );
      if (!news) return;
      if (fitting) arrived = true;
      else void fit();
    });
    observer.observe(bar, { childList: true });
    return () => {
      observer.disconnect();
    };
  });

  $effect(() => {
    const node = row;
    if (!node || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      width = node.clientWidth;
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  });
</script>

{#snippet button(action: SelectionAction)}
  <Button
    data-bar-action
    loading={action.loading ?? false}
    disabled={action.disabled}
    aria-pressed={action.pressed}
    aria-describedby={action.describedby}
    onclick={action.onselect}>{action.label}</Button
  >
{/snippet}

<div class="selection-bar" bind:this={row}>
  <Toolbar label="Selection">
    <IconButton label="Leave selection" icon="close" onclick={onleave} />
    <span class="count"
      >{#if compact}<span aria-hidden="true">{count}</span><span class="spoken"
          >{count} selected</span
        >{:else}{count} selected{/if}</span
    >
    {#each main as action (action.id)}
      {@render button(action)}
    {/each}
    {@render download?.(compact)}
    {#each rest as action (action.id)}
      {@render button(action)}
    {/each}
    <!-- Always here: a button that comes and goes would lose the focus a dialog gives back. -->
    <span class="more" hidden={over === 0}>
      <MenuButton
        label="More"
        icon={compact ? "menu" : undefined}
        items={actions
          .filter((action) => gone.has(action.id))
          .map((action) => ({
          id: action.id,
          label: action.label,
          disabled: (action.disabled ?? false) || (action.loading ?? false),
          onselect: action.onselect,
        }))}
      />
    </span>
  </Toolbar>
  {@render extra?.()}
  {#if note}<p class="note" aria-hidden="true" data-selection-note>{note}</p>{/if}
</div>

<style>
  .selection-bar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }
  .selection-bar > :global([role="toolbar"]) {
    flex: 1;
    min-width: 0;
    flex-wrap: nowrap;
  }
  .selection-bar > :global([role="toolbar"] > *) {
    flex: none;
    white-space: nowrap;
  }
  /* What Download says hangs below the bar, over the pictures: a line in the bar would move the
     buttons or the grid. */
  .selection-bar :global([data-download-note]:not(.empty)) {
    position: absolute;
    inset-inline: 0;
    inset-block-start: 100%;
    z-index: var(--layer-menu);
    padding: var(--space-1) var(--over-inset);
    background: var(--surface);
    border-block-end: 1px solid var(--line);
    white-space: normal;
  }
  /* Hangs below the bar like Download's words, over the pictures, so that nothing moves. */
  .note {
    position: absolute;
    inset-inline: 0;
    inset-block-start: 100%;
    /* Under what Download says, which lies in the same place. */
    z-index: calc(var(--layer-menu) - 1);
    margin: 0;
    padding: var(--space-1) var(--over-inset);
    background: var(--surface);
    border-block-end: 1px solid var(--line);
    color: var(--ink);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .spoken {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  .more:not([hidden]) {
    display: contents;
  }
  .count {
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
</style>
