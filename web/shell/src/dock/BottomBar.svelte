<script lang="ts">
  import { IconButton, MenuButton, Toolbar } from "@stube/ui";
  import type { Snippet } from "svelte";
  import Mark from "../apps/Mark.svelte";
  import type { Windows } from "../context/windows.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    windows,
    onhome,
    onsearch,
    end,
  }: {
    windows: Windows;
    /** Sets the window in front aside. */
    onhome: () => void;
    /** Opens the launcher as a full page. */
    onsearch: () => void;
    /** After the switcher: tray and account menu, named under their icons. */
    end?: Snippet<[boolean]>;
  } = $props();

  // Home, unless a window is in front.
  const front = $derived(windows.focusedEntry() !== undefined);

  // Most recently used first, one entry per window (design D15). Windows of one app are
  // numbered in the order they opened, so their entries can be told apart.
  const open = $derived.by(() => {
    // Windows of one app, in the order they opened.
    const seen: Record<string, number> = {};
    const numbers: Record<string, number> = {};
    for (const entry of windows.entries()) {
      const n = (seen[entry.title] ?? 0) + 1;
      seen[entry.title] = n;
      numbers[entry.id] = n;
    }
    return windows.desktop.windows.flatMap((w) => {
      const entry = windows.get(w.id);
      if (!entry) return [];
      const label =
        (seen[entry.title] ?? 0) > 1
          ? `${entry.title} ${String(numbers[w.id])}`
          : entry.title;
      return [
        {
          id: w.id,
          label,
          onselect: () => {
            windows.focus(w.id);
          },
        },
      ];
    });
  });

  /** The width of `--touch-target`, the least a button takes. */
  const TARGET = 44;
  let bar: HTMLElement | undefined = $state();
  /** The names do not fit side by side: only what is in front shows its own. */
  let crowded = $state(false);

  $effect(() => {
    const row = bar?.querySelector<HTMLElement>("[role=toolbar]");
    if (!row) return;
    const names = () => row.querySelectorAll<HTMLElement>(".caption");
    const measure = () => {
      let needed = 0;
      for (const name of names())
        needed += Math.max(TARGET, name.getBoundingClientRect().width);
      crowded = needed > row.getBoundingClientRect().width;
    };
    // The names as well: a font that arrives late changes only them. A hidden one keeps its width.
    const resized = new ResizeObserver(measure);
    const watch = () => {
      resized.disconnect();
      for (const each of [row, ...names()]) resized.observe(each);
    };
    watch();
    // Such as the button of a running task.
    const changed = new MutationObserver(watch);
    changed.observe(row, { childList: true, subtree: true });
    return () => {
      resized.disconnect();
      changed.disconnect();
    };
  });
</script>

{#snippet mark()}<Mark />{/snippet}

<!-- Named like the dock, so F6 and focus restore find it in either mode. -->
<nav
  bind:this={bar}
  class={["bottom-bar", { crowded }]}
  data-dock
  aria-label={t.dock.label}
>
  <Toolbar label={t.common.apps}>
    <IconButton
      label={t.common.home}
      icon="household"
      face={mark}
      size="lg"
      caption={t.common.home}
      aria-current={front ? undefined : "true"}
      onclick={onhome}
    />
    <!-- The launcher opens with the cursor in its field. -->
    <IconButton
      label={t.common.search}
      icon="search"
      size="lg"
      caption={t.common.search}
      aria-haspopup="dialog"
      onclick={onsearch}
    />
    {#if open.length}
      <span class="switcher">
        <MenuButton
          label={t.dock.openApps}
          icon="menu"
          size="lg"
          caption={t.common.apps}
          current={front}
          items={open}
        />
      </span>
    {/if}
    {@render end?.(true)}
  </Toolbar>
</nav>

<style>
  .bottom-bar {
    grid-area: dock;
    display: flex;
    justify-content: center;
    box-sizing: border-box;
    /* Or the names would widen the bar, and always fit. */
    min-inline-size: 0;
    padding: var(--space-1);
    padding-block-end: max(var(--space-1), env(safe-area-inset-bottom));
    border-block-start: 1px solid var(--edge);
    background: var(--surface-sunken);
    z-index: var(--layer-dock);
  }

  /* Spread out, so that the names keep apart. */
  .bottom-bar :global([role="toolbar"]) {
    flex: 1;
    min-inline-size: 0;
    justify-content: space-around;
    column-gap: 0;
  }
  .bottom-bar :global(.captioned) {
    flex: none;
  }
  /* The line stays, so that all icons are level, and so does the width, to be measured. */
  .crowded :global(.captioned:not([aria-current="true"]) .caption) {
    margin-inline: -100vw;
    visibility: hidden;
  }
  .crowded {
    overflow-x: clip;
  }

  /* Touch targets (design D14); `lg` controls are already `--touch-target` tall. */
  .bottom-bar :global(button:not([role="switch"])) {
    min-inline-size: var(--touch-target);
    min-block-size: var(--touch-target);
  }
</style>
