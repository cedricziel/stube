<script lang="ts">
  import { isTypeAheadKey, navTarget, TypeAhead } from "./focus.ts";
  import Icon from "./Icon.svelte";
  import type { MenuItem } from "./types.ts";

  let {
    id,
    items,
    label,
    anchor,
    focus = "first",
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
    /** After the menu opens or closes; `restore` is true when focus should return to the opener. */
    ontoggle?: (open: boolean, restore: boolean) => void;
  } = $props();

  let menu: HTMLElement | undefined = $state();
  let restore = false;
  const typeAhead = new TypeAhead();

  const entries = (): HTMLElement[] =>
    menu
      ? [
          ...menu.querySelectorAll<HTMLElement>(
            "[role=menuitem]:not(:disabled)",
          ),
        ]
      : [];

  function close(focusOpener: boolean): void {
    restore = focusOpener;
    if (menu?.matches(":popover-open")) menu.hidePopover();
  }

  function onkeydown(event: KeyboardEvent): void {
    const list = entries();
    const at = list.indexOf(document.activeElement as HTMLElement);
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
      const typed = typeAhead.push(event.key);
      // Repeating one letter cycles through the items it starts.
      const search = /^(.)\1+$/.test(typed) ? typed.charAt(0) : typed;
      // A run of keys matches from the current item; a new key moves past it.
      const start = search.length > 1 ? at : at + 1;
      [...list.slice(start), ...list.slice(0, start)]
        .find((el) => el.textContent.trim().toLowerCase().startsWith(search))
        ?.focus();
    } else return;
    event.preventDefault();
  }
</script>

<div
  bind:this={menu}
  {id}
  class="menu"
  popover="auto"
  role="menu"
  tabindex="-1"
  aria-label={label}
  style:position-anchor={anchor}
  {onkeydown}
  ontoggle={(event) => {
    const open = event.newState === "open";
    if (open)
      entries()
        .at(focus === "first" ? 0 : -1)
        ?.focus();
    // An item that moved focus elsewhere (an inline rename, say) keeps it there.
    const active = document.activeElement;
    const lost = active === document.body || menu?.contains(active) === true;
    ontoggle?.(open, restore && lost);
    restore = false;
  }}
>
  {#each items as item, i (item.id)}
    {#if item.danger && i > 0 && !items[i - 1]?.danger}
      <div class="separator" role="separator"></div>
    {/if}
    <button
      type="button"
      role="menuitem"
      tabindex="-1"
      class:danger={item.danger}
      disabled={item.disabled}
      onclick={() => {
        close(true);
        item.onselect();
      }}
    >
      {#if item.icon}<Icon name={item.icon} size="sm" />{/if}
      {item.label}
    </button>
  {/each}
</div>

<style>
  .menu {
    inset: auto;
    top: anchor(bottom);
    left: anchor(left);
    position-try-fallbacks: flip-block, flip-inline;
    min-width: 10rem;
    margin: var(--space-1) 0;
    padding: var(--space-1);
    border: 1px solid var(--edge);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
  }
  [role="menuitem"] {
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
  [role="menuitem"]:hover:not(:disabled),
  [role="menuitem"]:focus-visible {
    outline: none;
    background: var(--surface-hover);
  }
  [role="menuitem"]:disabled {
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
</style>
