<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { Button, IconButton, MenuButton, Toolbar } from "@stube/ui";

  export interface SelectionAction {
    readonly id: string;
    readonly label: string;
    readonly onselect: () => void;
    readonly loading?: boolean;
    readonly disabled?: boolean;
    /** A main action: it stays in the bar until all others are in "More". */
    readonly keep?: boolean;
    /** Not about the chosen items, so it stands after Download. */
    readonly trailing?: boolean;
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
  }: {
    count: number;
    actions: readonly SelectionAction[];
    onleave: () => void;
    /** Download, a main action that draws itself and so never goes into "More". */
    download?: Snippet | undefined;
    /** What keeps its own keys, so it stands beside the toolbar rather than in it. */
    extra?: Snippet | undefined;
  } = $props();

  let row: HTMLElement | undefined = $state();
  /** How many actions are in "More". */
  let over = $state(0);
  let width = $state(0);
  let run = 0;
  /** The focus in the bar before its actions changed. */
  let held: Element | null = null;

  async function fit(): Promise<void> {
    const mine = ++run;
    fitting = true;
    over = 0;
    await tick();
    while (mine === run && over < actions.length && overflows()) {
      over += 1;
      await tick();
    }
    if (mine === run) fitting = false;
    // The action that had the focus is in "More" now: that is where it went.
    if (mine === run && held && !held.isConnected)
      row?.querySelector<HTMLElement>(".more button")?.focus();
  }

  /** The actions in the order they give up their place. */
  const leaving = $derived([
    ...actions.filter((action) => !action.keep).reverse(),
    ...actions.filter((action) => action.keep).reverse(),
  ]);
  const gone = $derived(new Set(leaving.slice(0, over).map((action) => action.id)));
  const shown = $derived(actions.filter((action) => !gone.has(action.id)));
  /** Download stands before the trailing actions. A button must not change sides, or it loses focus. */
  const before = $derived(shown.filter((action) => !action.trailing));
  const after = $derived(shown.filter((action) => action.trailing));

  let fitting = false;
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

  // Download is fetched when first shown, so it can arrive after the bar was measured.
  $effect(() => {
    const node = row;
    if (!node) return;
    const observer = new MutationObserver(() => {
      if (!fitting && over < actions.length && overflows()) void fit();
    });
    observer.observe(node, { childList: true, subtree: true });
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
    loading={action.loading ?? false}
    disabled={action.disabled}
    aria-pressed={action.pressed}
    onclick={action.onselect}>{action.label}</Button
  >
{/snippet}

<div class="selection-bar" bind:this={row}>
  <Toolbar label="Selection">
    <IconButton label="Leave selection" icon="close" onclick={onleave} />
    <span class="count">{count} selected</span>
    {#each before as action (action.id)}
      {@render button(action)}
    {/each}
    {@render download?.()}
    {#each after as action (action.id)}
      {@render button(action)}
    {/each}
    <!-- Always here: a button that comes and goes would lose the focus a dialog gives back. -->
    <span class="more" hidden={over === 0}>
      <!-- On the narrowest phones the word does not fit beside Download. -->
      <MenuButton
        label="More"
        icon={width > 0 && width < 340 ? "menu" : undefined}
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
  .more:not([hidden]) {
    display: contents;
  }
  .count {
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
</style>
