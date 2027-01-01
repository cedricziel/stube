<script lang="ts">
  import { Icon, IconButton, Menu, Toolbar } from "@stube/ui";
  import type { Snippet } from "svelte";
  import AppTile from "../apps/AppTile.svelte";
  import type { ManifestModule } from "../boot/types.ts";
  import type { Windows } from "../context/windows.ts";
  import type { DockPosition } from "../wm/index.ts";
  import Clock from "./Clock.svelte";
  import { type DockItem, dockItems, iconOf, isMod, nameOf } from "./dock.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    windows,
    modules,
    pinned,
    position = "bottom",
    apple,
    locale,
    onsearch,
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
    /** How the clock writes the date and time. */
    locale?: string | undefined;
    /** Opens search; without it there is no search field. */
    onsearch?: (() => void) | undefined;
    /** Before the apps: the launcher button. */
    start?: Snippet;
    /** After the apps: tray, mini-player host and account menu. */
    end?: Snippet<[boolean]>;
  } = $props();

  const id = $props.id();
  const shortcut = $derived(apple ? "⌘K" : `${t.keys.ctrl} K`);
  const items = $derived(dockItems(modules, pinned, windows));
  const active = $derived(windows.focusedEntry()?.module.id);
  const menuId = (item: DockItem) => `${id}-${item.module.id}-windows`;
  const buttonId = (item: DockItem) => `${id}-${item.module.id}`;
  /** The app whose window list is open. */
  let listed: string | null = $state(null);

  function label({ module, windows: list, badge }: DockItem): string {
    const parts = [nameOf(module)];
    if (list.length) parts.push(t.dock.windows(list.length));
    if (badge !== null) parts.push(t.dock.badge(badge));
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

<nav class="dock {position}" data-dock aria-label={t.dock.label}>
  <div class="card">
    <Toolbar
      label={t.common.apps}
      orientation={position === "bottom" ? "horizontal" : "vertical"}
    >
      {@render start?.()}
      {#if start}<span class="divider" aria-hidden="true"></span>{/if}
      <!-- Scrolls when there are more apps than room, so search stays in reach. -->
      <span class="apps">
        {#each items as item (item.module.id)}
          {const anchor = $derived(`--${id}-${item.module.id}`)}
          {const several = $derived(item.windows.length > 1)}
          <span
            class={[
              "item",
              {
                running: item.windows.length > 0,
                active: item.module.id === active,
              },
            ]}
          >
            <IconButton
              id={buttonId(item)}
              label={label(item)}
              icon={iconOf(item.module)}
              face={tile}
              size="lg"
              tip={nameOf(item.module)}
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
            {#snippet tile()}
              <AppTile app={item.module.id} icon={iconOf(item.module)} />
            {/snippet}
            {#if item.badge !== null}
              <span class="badge" aria-hidden="true">
                {item.badge > 99 ? "99+" : item.badge}
              </span>
            {/if}
            {#if several}
              <Menu
                id={menuId(item)}
                label={t.dock.windowsOf(nameOf(item.module))}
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
      </span>
      <span class="spacer" aria-hidden="true"></span>
      {#if onsearch}
        <button
          type="button"
          class="search"
          aria-label={t.dock.searchWith(shortcut)}
          aria-haspopup="dialog"
          onclick={onsearch}
        >
          <Icon name="search" />
          <span class="word">{t.common.search}</span>
          <kbd>{shortcut}</kbd>
        </button>
      {/if}
      {@render end?.(false)}
      <Clock {locale} />
    </Toolbar>
  </div>
</nav>

<style>
  .dock {
    grid-area: dock;
    display: flex;
    box-sizing: border-box;
    min-inline-size: 0;
    z-index: var(--layer-dock);
  }

  .dock.bottom {
    block-size: var(--dock);
    padding: 0 var(--space-2) var(--space-2);
  }

  .dock.left,
  .dock.right {
    inline-size: var(--dock);
    padding: var(--space-1);
  }

  /* A card floating over the desktop, not a strip across it. */
  .card {
    container-type: size;
    flex: 1;
    box-sizing: border-box;
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--edge);
    border-radius: var(--radius-lg);
    background: var(--surface-raised);
    box-shadow: var(--shadow-window);
  }

  .left .card,
  .right .card {
    padding: var(--space-2) var(--space-1);
  }

  .card > :global([role="toolbar"]) {
    block-size: 100%;
  }

  .divider {
    align-self: stretch;
    margin: var(--space-2);
    border-inline-start: 1px solid var(--line);
  }

  .apps {
    display: flex;
    flex: 0 1 auto;
    gap: var(--space-1);
    min-inline-size: 0;
    /* Room for the focus ring, the badge and the running mark inside the scrolled box. */
    padding: var(--space-1) 2px;
    margin-block: calc(-1 * var(--space-1));
    overflow: auto hidden;
    scrollbar-width: none;
  }

  .left .apps,
  .right .apps {
    flex-direction: column;
    min-block-size: 0;
    padding: 2px var(--space-1);
    margin-block: 0;
    margin-inline: calc(-1 * var(--space-1));
    overflow: hidden auto;
  }

  .spacer {
    flex: 1;
  }

  .search {
    container-type: inline-size;
    display: flex;
    /* Gives way long before the apps do. */
    flex: 0 100 20rem;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: var(--control-lg);
    block-size: var(--control-md);
    padding-inline: var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-full);
    background: var(--surface-sunken);
    color: var(--ink-muted);
    font: var(--type-body);
    cursor: pointer;
  }

  .search:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .word {
    flex: 1;
    overflow: hidden;
    text-align: start;
  }

  kbd {
    font: var(--type-meta);
    white-space: nowrap;
  }

  /* Less room: the date goes first; a narrow search field is only its icon. */
  @container (width < 52rem) {
    .card :global(.clock .date) {
      display: none;
    }
  }

  @container (width < 9rem) {
    .word,
    kbd {
      display: none;
    }
  }

  /* A side dock is too narrow for words. */
  .left .search,
  .right .search {
    flex: none;
    justify-content: center;
    inline-size: var(--control-lg);
    padding: 0;
  }

  .left :is(.word, kbd),
  .right :is(.word, kbd),
  .dock:is(.left, .right) :global(.clock) {
    display: none;
  }

  .left .divider,
  .right .divider {
    border-inline-start: 0;
    border-block-start: 1px solid var(--line);
  }

  .item {
    position: relative;
    display: inline-grid;
  }
  /* The running mark under the icon; the focused app's is wider and in glow. */
  .running::after {
    content: "";
    position: absolute;
    inset-block-end: -3px;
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
