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
    end,
  }: {
    windows: Windows;
    /** Opens the launcher as a full page. */
    onhome: () => void;
    /** After the switcher: tray and account menu. */
    end?: Snippet;
  } = $props();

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
</script>

{#snippet mark()}<Mark />{/snippet}

<!-- Named like the dock, so F6 and focus restore find it in either mode. -->
<nav class="bottom-bar" data-dock aria-label={t.dock.label}>
  <Toolbar label={t.common.apps}>
    <IconButton
      label={t.common.launcher}
      icon="household"
      face={mark}
      size="lg"
      aria-haspopup="dialog"
      onclick={onhome}
    />
    <!-- The launcher opens with the cursor in its field. -->
    <IconButton
      label={t.common.search}
      icon="search"
      size="lg"
      aria-haspopup="dialog"
      onclick={onhome}
    />
    {#if open.length}
      <span class="switcher">
        <MenuButton
          label={t.dock.openApps}
          icon="menu"
          size="lg"
          items={open}
        />
      </span>
    {/if}
    {@render end?.()}
  </Toolbar>
</nav>

<style>
  .bottom-bar {
    grid-area: dock;
    display: flex;
    justify-content: center;
    box-sizing: border-box;
    padding: var(--space-1) var(--space-2);
    padding-block-end: max(var(--space-1), env(safe-area-inset-bottom));
    border-block-start: 1px solid var(--edge);
    background: var(--surface-sunken);
    z-index: var(--layer-dock);
  }

  /* Touch targets (design D14); `lg` controls are already `--touch-target` tall. */
  .bottom-bar :global(button:not([role="switch"])) {
    min-inline-size: var(--touch-target);
    min-block-size: var(--touch-target);
  }
</style>
