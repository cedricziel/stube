<script lang="ts">
  import { IconButton, MenuButton, Toolbar } from "@stube/ui";
  import type { Snippet } from "svelte";
  import type { Windows } from "../context/windows.ts";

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
    const entries = windows.entries();
    const numbered = (id: string, title: string): string => {
      const same = entries.filter((e) => e.title === title);
      return same.length > 1
        ? `${title} ${String(same.findIndex((e) => e.id === id) + 1)}`
        : title;
    };
    return windows.desktop.windows.flatMap((w) => {
      const entry = windows.get(w.id);
      return entry
        ? [
            {
              id: w.id,
              label: numbered(w.id, entry.title),
              onselect: () => {
                windows.focus(w.id);
              },
            },
          ]
        : [];
    });
  });
</script>

<!-- Named like the dock, so F6 and focus restore find it in either mode. -->
<nav class="bottom-bar" aria-label="Dock">
  <Toolbar label="Apps">
    <IconButton
      label="Home"
      icon="search"
      size="lg"
      aria-haspopup="dialog"
      onclick={onhome}
    />
    {#if open.length}
      <span class="switcher">
        <MenuButton label="Open apps" icon="menu" size="lg" items={open} />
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
  .bottom-bar :global(button) {
    min-inline-size: var(--touch-target);
    min-block-size: var(--touch-target);
  }
</style>
