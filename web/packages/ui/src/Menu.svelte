<script lang="ts">
  import {
    isTypeAheadKey,
    navTarget,
    TypeAhead,
    typeAheadMatch,
  } from "./focus.ts";
  import Icon from "./Icon.svelte";
  import type { MenuItem } from "./types.ts";

  let {
    id,
    items,
    label,
    anchor,
    focus = "first",
    invoker,
    at,
    ontoggle,
  }: {
    /** The popover's id; a `MenuButton` points `popovertarget` at it. */
    id: string;
    items: readonly MenuItem[];
    /** The menu's accessible name, usually its button's text. */
    label: string;
    /** A CSS anchor name the menu opens beside, such as `--files-actions`. */
    anchor?: string | undefined;
    /** The item that takes focus when the menu opens. */
    focus?: "first" | "last";
    /** The button that opened the menu. In an app the browser gives no focus back to it. */
    invoker?: (() => HTMLElement | undefined) | undefined;
    /**
     * A point of the window: the menu is a context menu, open there while this is set. It closes on
     * a press outside, a scroll, or when the window gets another width or less height than it had;
     * clear it then, in `ontoggle`. A window that only gets taller keeps it: a phone's keyboard goes
     * when the menu takes the focus from a search field.
     */
    at?: { x: number; y: number } | null | undefined;
    /** After the menu opens or closes; `restore` is true when focus should return to the opener. */
    ontoggle?: (open: boolean, restore: boolean) => void;
  } = $props();

  let menu: HTMLElement | undefined = $state();
  const iconed = $derived(
    items.some((item) => item.icon ?? item.checked !== undefined),
  );
  const radio = (item?: MenuItem): boolean => item?.checked !== undefined;
  /** The items of one choice are one part, which becomes their group; every other item is its own. */
  const parts = $derived.by(() => {
    const parts: MenuItem[][] = [];
    for (const item of items)
      if (radio(item) && radio(parts.at(-1)?.[0])) parts.at(-1)?.push(item);
      else parts.push([item]);
    return parts;
  });
  let restore = false;
  const typeAhead = new TypeAhead();

  // Every button of the menu is an item of one kind or the other.
  const entries = (): HTMLElement[] => [
    ...(menu?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? []),
  ];

  /** What has the focus in the menu's own tree: a module is in a shadow root. */
  const focused = (): Element | null =>
    menu
      ? (menu.getRootNode() as Document | ShadowRoot).activeElement
      : document.activeElement;

  function close(focusOpener: boolean): void {
    restore = focusOpener;
    // Before anything is chosen, as a dialog remembers what had the focus when it opened.
    if (focusOpener)
      (at ? opener : invoker?.())?.focus({ preventScroll: true });
    if (menu?.matches(":popover-open")) menu.hidePopover();
  }

  let opener: HTMLElement | null = null;

  // Not `popover="auto"`: that one closes again when the button that asked for it is let go.
  $effect(() => {
    const point = at;
    const node = menu;
    if (!node || !point) return;
    const active = focused();
    if (!node.contains(active)) opener = active as HTMLElement | null;
    if (node.matches(":popover-open")) node.hidePopover();
    node.style.left = `${String(point.x)}px`;
    node.style.top = `${String(point.y)}px`;
    node.showPopover();
    const { width, height } = node.getBoundingClientRect();
    node.style.left = `${String(Math.max(0, Math.min(point.x, window.innerWidth - width)))}px`;
    node.style.top = `${String(Math.max(0, Math.min(point.y, window.innerHeight - height)))}px`;
    // With nothing to choose yet, the menu itself still hears Escape and the arrow keys.
    (entries()[0] ?? node).focus({ preventScroll: true });
    const away = (event: Event): void => {
      if (!event.composedPath().includes(node)) close(false);
    };
    // A resize from just before the menu opened is told a frame later: this is that size already.
    const { innerWidth, innerHeight } = window;
    const moved = (): void => {
      if (window.innerWidth !== innerWidth || window.innerHeight < innerHeight)
        close(true);
    };
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("wheel", away, true);
    window.addEventListener("resize", moved);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("wheel", away, true);
      window.removeEventListener("resize", moved);
    };
  });

  function onkeydown(event: KeyboardEvent): void {
    const list = entries();
    const at = list.indexOf(focused() as HTMLElement);
    const to = navTarget(event.key, at, list.length, {
      orientation: "vertical",
      wrap: true,
    });
    if (to !== undefined) list[to]?.focus();
    else if (event.key === "Escape") close(true);
    else if (event.key === "Tab") {
      close(false);
      return;
    } else if (event.key === " " && !typeAhead.running) {
      // Space activates the item, as it does any button.
      return;
    } else if (isTypeAheadKey(event)) {
      const match = typeAheadMatch(
        typeAhead.push(event.key),
        at,
        list.length,
        (i) => list[i]?.textContent.trim() ?? "",
      );
      if (match !== undefined) list[match]?.focus();
    } else return;
    event.preventDefault();
  }
</script>

<div
  bind:this={menu}
  {id}
  class={["menu", { at: at !== undefined }]}
  popover={at === undefined ? "auto" : "manual"}
  role="menu"
  tabindex="-1"
  aria-label={label}
  style:position-anchor={anchor}
  {onkeydown}
  oncontextmenu={(event) => {
    // Where the menu key asks on release, that release is in the menu already.
    if (at) event.preventDefault();
  }}
  ontoggle={(event) => {
    const open = event.newState === "open";
    if (open && !at)
      entries()
        .at(focus === "first" ? 0 : -1)
        ?.focus();
    // An item that moved focus elsewhere (an inline rename, say) keeps it there.
    const active = focused();
    const lost =
      active === null ||
      active === document.body ||
      menu?.contains(active) === true;
    ontoggle?.(open, restore && lost);
    restore = false;
  }}
>
  {#each parts as part, i (part[0]?.id)}
    {#if part[0]?.danger && i > 0 && !parts[i - 1]?.[0]?.danger}
      <div class="separator" role="separator"></div>
    {/if}
    <div role={radio(part[0]) ? "group" : "none"}>
      {#each part as item (item.id)}
        {const icon = $derived(
          item.checked ? "check" : radio(item) ? undefined : item.icon,
        )}
        <button
          type="button"
          role={radio(item) ? "menuitemradio" : "menuitem"}
          aria-checked={item.checked}
          tabindex="-1"
          aria-keyshortcuts={item.hint}
          class={{ danger: item.danger }}
          disabled={item.disabled}
          onclick={() => {
            close(true);
            item.onselect();
          }}
        >
          {#if icon}<Icon name={icon} size="sm" />
          {:else if iconed}<span class="no-icon"></span>{/if}
          {item.label}
          {#if item.hint}<span class="hint" aria-hidden="true">
              {item.keyLabel ?? item.hint}
            </span>{/if}
        </button>
      {/each}
    </div>
  {/each}
</div>

<style>
  /* Keeps labels aligned when only some items have icons. */
  .no-icon {
    flex: none;
    inline-size: var(--icon-sm);
  }

  .menu {
    inset: auto;
    top: anchor(bottom);
    /* The margin keeps the menu off the window's edge; it still lines up with its button. */
    left: calc(anchor(left) - var(--space-2));
    /* Both flips together for a button in a corner, where one flip alone still overflows.
       Five at most: Chromium ignores the rest. */
    position-try-fallbacks:
      flip-block,
      flip-inline,
      flip-block flip-inline,
      --low,
      --low-end;
    /* With very large text 10rem is wider than a phone, and no side of the button fits it. */
    box-sizing: border-box;
    --room: calc(100vw - 2 * var(--space-2));
    min-width: min(10rem, var(--room));
    max-width: var(--room);
    overflow-wrap: anywhere;
    /* A long menu scrolls instead of leaving the window. */
    max-height: min(24rem, 70vh);
    overflow-y: auto;
    margin: var(--space-1) var(--space-2);
    padding: var(--space-1);
    border: 1px solid var(--edge);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
  }
  /* A phone can be too narrow for the menu on either side of its button, and with large text too
     low for it above and below. */
  @media (max-width: 480px) and (min-height: 400px) {
    .menu {
      position-try-fallbacks:
        flip-block,
        flip-inline,
        --edge,
        flip-block --edge,
        --low-end;
    }
  }
  /* Along the window's edge. */
  @position-try --edge {
    left: auto;
    right: 0;
  }
  /* A window too low for the menu above or below its button: along the bottom, over the button. */
  @position-try --low {
    top: auto;
    bottom: 0;
  }
  @position-try --low-end {
    inset: auto 0 0 auto;
  }
  .menu:focus {
    outline: none;
  }
  .menu.at {
    position: fixed;
    margin: 0;
    position-try-fallbacks: none;
  }
  .hint {
    margin-inline-start: auto;
    padding-inline-start: var(--space-4);
    color: var(--ink-muted);
  }
  /* A key says nothing on a touch screen. */
  @media (hover: none) {
    .hint {
      display: none;
    }
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    width: 100%;
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }
  button:hover:not(:disabled),
  button:focus-visible {
    outline: none;
    background: var(--surface-hover);
  }
  button:disabled {
    color: var(--ink-disabled);
    cursor: not-allowed;
  }
  .danger {
    color: var(--danger);
  }
  .separator {
    height: 1px;
    margin: var(--space-1) 0;
    background: var(--line);
  }
  @media (pointer: coarse) {
    button {
      min-height: var(--touch-target);
    }
  }
</style>
