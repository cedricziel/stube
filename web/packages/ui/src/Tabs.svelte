<script lang="ts" generics="T extends string">
  import type { Snippet } from "svelte";
  import { navTarget } from "./focus.ts";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./types.ts";

  interface Tab {
    id: T;
    label: string;
    icon?: IconName;
  }

  let {
    label,
    tabs,
    selected = $bindable(),
    onchange,
    panel,
  }: {
    /** Names the tab list. */
    label: string;
    tabs: readonly Tab[];
    /** The selected tab's id; the first tab when unset. */
    selected?: T;
    onchange?: ((id: T) => void) | undefined;
    /** Renders the selected tab's panel. */
    panel: Snippet<[T]>;
  } = $props();

  const id = $props.id();
  const current = $derived(
    tabs.find((tab) => tab.id === selected)?.id ?? tabs[0]?.id,
  );

  function select(index: number, focus: boolean): void {
    const tab = tabs[index];
    if (!tab) return;
    if (focus) document.getElementById(`${id}-tab-${String(index)}`)?.focus();
    if (tab.id === current) return;
    selected = tab.id;
    onchange?.(tab.id);
  }
</script>

<div class="tabs">
  <div
    class="list"
    role="tablist"
    tabindex="-1"
    aria-label={label}
    onkeydown={(event) => {
      const at = tabs.findIndex((tab) => tab.id === current);
      const to = navTarget(event.key, at, tabs.length, {
        orientation: "horizontal",
        wrap: true,
      });
      if (to === undefined) return;
      event.preventDefault();
      select(to, true);
    }}
  >
    {#each tabs as tab, i (tab.id)}
      <button
        id="{id}-tab-{i}"
        type="button"
        role="tab"
        class="tab"
        tabindex={tab.id === current ? 0 : -1}
        aria-selected={tab.id === current}
        aria-controls="{id}-panel"
        onclick={() => {
          select(i, false);
        }}
      >
        {#if tab.icon}<Icon name={tab.icon} size="sm" />{/if}
        {tab.label}
      </button>
    {/each}
  </div>
  {#if current !== undefined}
    <div
      id="{id}-panel"
      class="panel"
      role="tabpanel"
      tabindex="0"
      aria-labelledby="{id}-tab-{tabs.findIndex((tab) => tab.id === current)}"
    >
      {@render panel(current)}
    </div>
  {/if}
</div>

<style>
  .list {
    display: flex;
    gap: var(--space-1);
    border-bottom: 1px solid var(--line);
  }
  .tab {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--control-md);
    padding: 0 var(--space-3);
    margin-bottom: -1px;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    cursor: pointer;
  }
  .tab:hover {
    color: var(--ink);
  }
  .tab[aria-selected="true"] {
    border-bottom-color: var(--accent);
    color: var(--accent-ink);
  }
  .tab:focus-visible,
  .panel:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .panel {
    padding: var(--space-4) 0;
    border-radius: var(--radius-sm);
  }
</style>
