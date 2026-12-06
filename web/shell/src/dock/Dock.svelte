<script lang="ts">
  import { IconButton, Menu, Toolbar } from "@stube/ui";
  import type { Snippet } from "svelte";
  import type { ManifestModule } from "../boot/types.ts";
  import type { Windows } from "../context/windows.ts";
  import type { DockPosition } from "../wm/index.ts";
  import { type DockItem, dockItems, iconOf, isMod, nameOf } from "./dock.ts";

  let {
    windows,
    modules,
    pinned,
    position = "bottom",
    apple,
    start,
    end,
  }: {
    windows: Windows;
    /** The manifest's enabled modules, in dock order. */
    modules: readonly ManifestModule[];
    /** Module ids in the order the person pinned them. */
    pinned: readonly string[];
    position?: DockPosition;
    /** Whether `Mod` is ⌘ rather than Ctrl. */
    apple: boolean;
    /** Before the apps: the launcher button. */
    start?: Snippet;
    /** After the apps: tray, mini-player host and account menu. */
    end?: Snippet;
  } = $props();

  const id = $props.id();
  const items = $derived(dockItems(modules, pinned, windows));
  const active = $derived(windows.focusedEntry()?.module.id);
  const menuId = (item: DockItem) => `${id}-${item.module.id}-windows`;
  const buttonId = (item: DockItem) => `${id}-${item.module.id}`;
  /** The app whose window list is open. */
  let listed: string | null = $state(null);

  function label({ module, windows: list, badge }: DockItem): string {
    const parts = [nameOf(module)];
    if (list.length)
      parts.push(
        `${String(list.length)} ${list.length === 1 ? "window" : "windows"}`,
      );
    if (badge !== null) parts.push(`badge ${String(badge)}`);
    return parts.join(", ");
  }

  /**
   * No window: open one. One: focus or restore it. Several: the button's `popovertarget` toggles
   * their list, unless the click asks for a new window.
   */
  function activate(item: DockItem, newWindow: boolean, event: Event): void {
    const [only, ...more] = item.windows;
    if (more.length && !newWindow) return;
    event.preventDefault();
    if (newWindow || !only) windows.open(item.module, { newWindow });
    else windows.focus(only.id);
  }
</script>

<nav class="dock {position}" aria-label="Dock">
  <Toolbar
    label="Apps"
    orientation={position === "bottom" ? "horizontal" : "vertical"}
  >
    {@render start?.()}
    {#each items as item (item.module.id)}
      {@const anchor = `--${id}-${item.module.id}`}
      {@const several = item.windows.length > 1}
      <span
        class="item"
        class:running={item.windows.length > 0}
        class:active={item.module.id === active}
      >
        <IconButton
          id={buttonId(item)}
          label={label(item)}
          icon={iconOf(item.module)}
          size="lg"
          title={nameOf(item.module)}
          style="anchor-name: {anchor}"
          popovertarget={several ? menuId(item) : undefined}
          aria-haspopup={several ? "menu" : undefined}
          aria-controls={several ? menuId(item) : undefined}
          aria-expanded={several ? listed === item.module.id : undefined}
          onclick={(event: MouseEvent) => {
            activate(item, isMod(event, apple), event);
          }}
          onmousedown={(event: MouseEvent) => {
            // Middle click would start autoscrolling.
            if (event.button === 1) event.preventDefault();
          }}
          onauxclick={(event: MouseEvent) => {
            if (event.button === 1) activate(item, true, event);
          }}
        />
        {#if item.badge !== null}
          <span class="badge" aria-hidden="true">
            {item.badge > 99 ? "99+" : item.badge}
          </span>
        {/if}
        {#if several}
          <Menu
            id={menuId(item)}
            label="{nameOf(item.module)} windows"
            {anchor}
            items={item.windows.map((entry) => ({
              id: entry.id,
              label: entry.title,
              onselect: () => {
                windows.focus(entry.id);
              },
            }))}
            ontoggle={(open: boolean, restore: boolean) => {
              listed = open ? item.module.id : null;
              if (restore) document.getElementById(buttonId(item))?.focus();
            }}
          />
        {/if}
      </span>
    {/each}
    {@render end?.()}
  </Toolbar>
</nav>

<style>
  .dock {
    grid-area: dock;
    display: flex;
    align-items: center;
    justify-content: center;
    box-sizing: border-box;
    padding: var(--space-2);
    border: 0 solid var(--edge);
    background: var(--surface-sunken);
    z-index: var(--layer-dock);
  }

  .dock.bottom {
    block-size: var(--dock);
    border-block-start-width: 1px;
  }

  .dock.left,
  .dock.right {
    inline-size: var(--dock);
  }

  .dock.left {
    border-inline-end-width: 1px;
  }

  .dock.right {
    border-inline-start-width: 1px;
  }

  .item {
    position: relative;
    display: inline-grid;
  }
  /* The running mark under the icon; the focused app's is wider and in glow. */
  .running::after {
    content: "";
    position: absolute;
    inset-block-end: -2px;
    inset-inline-start: 50%;
    inline-size: 4px;
    block-size: 4px;
    border-radius: 50%;
    background: var(--accent);
    translate: -50% 0;
  }

  .active::after {
    inline-size: 12px;
    border-radius: var(--radius-full);
    background: var(--glow);
  }

  .badge {
    position: absolute;
    inset-block-start: -2px;
    inset-inline-end: -2px;
    min-inline-size: 1.25rem;
    padding: 0 var(--space-1);
    box-sizing: border-box;
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-meta);
    text-align: center;
  }
</style>
