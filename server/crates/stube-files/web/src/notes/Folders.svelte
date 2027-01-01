<script lang="ts">
  import { Icon, LineHeights } from "@stube/ui";
  import type { Row } from "./tree.ts";

  /** The folders and notes of a notebook as a tree. Only the rows in view are in the page. */
  let {
    label,
    rows,
    current,
    onopen,
    ontoggle,
  }: {
    label: string;
    rows: readonly Row[];
    /** The open note. */
    current: string | undefined;
    onopen: (id: string) => void;
    ontoggle: (id: string, open: boolean) => void;
  } = $props();

  const id = $props.id();
  const OVERSCAN = 8;
  /** One height for every row, so that a row's place is known before it is drawn. */
  const least = matchMedia("(pointer: coarse)").matches ? 44 : 32;
  let line = $state(0);
  const height = $derived(Math.max(least, line + 10));
  let viewport: HTMLElement | undefined = $state();
  let room = $state(0);
  let top = $state(0);
  /** The row the keyboard is on; the open note until a key moves it. */
  let chosen = $state<string>();
  const active = $derived.by(() => {
    const at = rows.findIndex((row) => row.entry.id === (chosen ?? current));
    return Math.max(0, at);
  });
  const from = $derived(Math.max(0, Math.floor(top / height) - OVERSCAN));
  const shown = $derived.by(() => {
    const slice = rows
      .slice(from, Math.ceil((top + (room || 600)) / height) + OVERSCAN)
      .map((row, at) => ({ row, at: from + at }));
    // `aria-activedescendant` names a row that is in the page, also when it is scrolled away.
    const row = rows[active];
    return row && !slice.some(({ at }) => at === active)
      ? [...slice, { row, at: active }]
      : slice;
  });

  // A note opened from elsewhere comes into view.
  $effect(() => {
    if (current === undefined) return;
    chosen = undefined;
    reveal(rows.findIndex((row) => row.entry.id === current));
  });

  function reveal(at: number): void {
    if (!viewport || at < 0) return;
    const y = at * height;
    if (y < viewport.scrollTop) viewport.scrollTop = y;
    else if (y + height > viewport.scrollTop + viewport.clientHeight)
      viewport.scrollTop = y + height - viewport.clientHeight;
  }

  function move(to: number): void {
    const at = Math.min(Math.max(to, 0), rows.length - 1);
    chosen = rows[at]?.entry.id;
    reveal(at);
  }

  function choose(row: Row | undefined): void {
    if (!row) return;
    chosen = row.entry.id;
    if (row.open === undefined) onopen(row.entry.id);
    else ontoggle(row.entry.id, !row.open);
  }

  function onkeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const row = rows[active];
    if (event.key === "ArrowDown") move(active + 1);
    else if (event.key === "ArrowUp") move(active - 1);
    else if (event.key === "Home") move(0);
    else if (event.key === "End") move(rows.length - 1);
    else if (event.key === "Enter" || event.key === " ") choose(row);
    else if (event.key === "ArrowRight" && row?.open !== undefined) {
      if (!row.open) ontoggle(row.entry.id, true);
      else if (rows[active + 1]?.level === row.level + 1) move(active + 1);
    } else if (event.key === "ArrowLeft" && row) {
      if (row.open) ontoggle(row.entry.id, false);
      else move(rows.findIndex((other) => other.entry.id === row.entry.parent));
    } else return;
    event.preventDefault();
  }
</script>

<LineHeights bind:body={line} />
<div
  class="tree"
  role="tree"
  tabindex="0"
  aria-label={label}
  aria-activedescendant={rows.length ? `${id}-${String(active)}` : undefined}
  bind:this={viewport}
  bind:clientHeight={room}
  onscroll={() => {
    top = viewport?.scrollTop ?? 0;
  }}
  {onkeydown}
>
  <div class="all" role="presentation" style:height="{rows.length * height}px">
    {#each shown as { row, at } (row.entry.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
      <div
        id="{id}-{at}"
        class={["row", { active: at === active }]}
        role="treeitem"
        aria-level={row.level}
        aria-posinset={row.place}
        aria-setsize={row.siblings}
        aria-expanded={row.open}
        aria-selected={row.entry.id === current}
        style:top="{at * height}px"
        style:height="{height}px"
        style:--level={row.level - 1}
        onclick={() => {
          choose(row);
        }}
      >
        <span class="turn">
          {#if row.open !== undefined}
            <Icon
              name={row.open ? "chevron-down" : "chevron-right"}
              size="sm"
            />
          {/if}
        </span>
        <span class="name">{row.title}</span>
      </div>
    {/each}
  </div>
</div>

<style>
  .tree {
    position: relative;
    block-size: 100%;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .tree:focus-visible {
    outline: none;
  }
  .tree:focus-visible .active {
    box-shadow: var(--focus-ring);
  }
  .all {
    position: relative;
  }
  .row {
    position: absolute;
    inset-inline: var(--space-2);
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline: calc(var(--space-1) + var(--level) * var(--space-4))
      var(--space-2);
    border-radius: var(--radius-sm);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    cursor: default;
    user-select: none;
  }
  .row:hover {
    background: var(--surface-hover);
  }
  .row[aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-weight: bold;
  }
  .turn {
    display: inline-grid;
    flex: none;
    inline-size: var(--space-4);
    color: var(--ink-muted);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
