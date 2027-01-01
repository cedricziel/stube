<script lang="ts" generics="T">
  import { isTypeAheadKey, TypeAhead, typeAheadMatch } from "./focus.ts";
  import { itemMenu, type Point } from "./item-menu.ts";
  import Button from "./Button.svelte";
  import Spinner from "./Spinner.svelte";
  import { uiTexts } from "./texts/index.ts";
  import type { CollectionProps } from "./types.ts";
  import { untrack } from "svelte";

  let {
    label,
    items,
    key,
    textOf,
    selection = "single",
    selected = $bindable([]),
    scrollTop = $bindable(0),
    initialActiveKey,
    revealKey,
    onselectionchange,
    onactivate,
    onpreview,
    onmenu,
    onkey,
    dragSource,
    row,
    empty,
    more,
    onmore,
    onselectall,
    rowHeight,
    cellWidth,
  }: CollectionProps<T> & {
    /** Row height in px; every row has this height, which virtualisation relies on. */
    rowHeight: number;
    /** Minimum cell width in px for a grid; a list has one column. */
    cellWidth?: number | undefined;
  } = $props();

  const texts = uiTexts();
  const id = $props.id();
  /** Rows rendered beyond the viewport on each side. */
  const OVERSCAN = 3;
  const typeAhead = new TypeAhead();
  let viewport: HTMLElement | undefined = $state();
  let height = $state(0);
  let width = $state(0);
  // Focus and the range anchor follow their items by key when `items` changes.
  let activeKey: string | undefined = $state(untrack(() => initialActiveKey));
  /** Where focus was, for when its item disappears. */
  let activeHint = 0;
  let anchorKey: string | undefined;

  const multiple = $derived(selection === "multiple");
  const chosen = $derived(new Set(selected));
  const indexOf = $derived(new Map(items.map((item, i) => [key(item), i])));
  const active = $derived(
    (activeKey === undefined ? undefined : indexOf.get(activeKey)) ??
      Math.max(0, Math.min(activeHint, items.length - 1)),
  );
  /** Selected keys still in `items`, for the announcement. */
  const count = $derived(selected.filter((k) => indexOf.has(k)).length);
  const columns = $derived(
    cellWidth ? Math.max(1, Math.floor(width / cellWidth)) : 1,
  );
  const rows = $derived(Math.ceil(items.length / columns));
  const first = $derived(
    Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN),
  );
  const last = $derived(
    Math.min(rows, Math.ceil((scrollTop + height) / rowHeight) + OVERSCAN),
  );
  const visible = $derived.by(() => {
    const start = first * columns;
    const end = last * columns;
    const rendered = items
      .slice(start, end)
      .map((item, i) => ({ item, k: key(item), index: start + i }));
    // aria-activedescendant must name a rendered row, even when scrolled away.
    const item = items[active];
    if (item !== undefined && (active < start || active >= end))
      rendered.push({ item, k: key(item), index: active });
    return rendered;
  });
  const pageRows = $derived(Math.max(1, Math.floor(height / rowHeight)));

  /** Rows left below the last one drawn when the next items are asked for. */
  const ahead = $derived(Math.max(Math.ceil(20 / columns), pageRows));
  // New for every `items`: a page that shows nothing, such as hidden files, must ask again.
  const end = $derived({ items, near: rows - last < ahead });
  $effect(() => {
    if (more === "idle" && end.near) untrack(() => onmore?.());
  });

  // A new viewport (after the empty state) opens at the bound position, as far as it reaches.
  // The owner may move it later, such as to the top for another sort; a scroll is already there.
  $effect(() => {
    if (!viewport || viewport.scrollTop === scrollTop) return;
    viewport.scrollTop = scrollTop;
    scrollTop = viewport.scrollTop;
  });

  function select(keys: readonly string[]): void {
    selected = keys;
    onselectionchange?.(keys);
  }

  function setActive(index: number): void {
    const item = items[index];
    activeHint = index;
    activeKey = item === undefined ? undefined : key(item);
  }

  function setAnchor(index: number): void {
    const item = items[index];
    anchorKey = item === undefined ? undefined : key(item);
  }

  /** The range anchor's index; a range started without one starts at the focused item. */
  function anchor(): number {
    const at = anchorKey === undefined ? undefined : indexOf.get(anchorKey);
    if (at !== undefined) return at;
    setAnchor(active);
    return active;
  }

  const keysBetween = (a: number, b: number): string[] =>
    items.slice(Math.min(a, b), Math.max(a, b) + 1).map(key);

  /** Moves the active item; `extend` selects from the anchor, `keep` leaves selection alone. */
  function moveTo(index: number, { extend = false, keep = false } = {}): void {
    const to = Math.min(Math.max(index, 0), items.length - 1);
    const item = items[to];
    if (item === undefined) return;
    const from = anchor();
    setActive(to);
    if (multiple && extend) select(keysBetween(from, to));
    else if (!(multiple && keep)) {
      setAnchor(to);
      select([key(item)]);
    }
    reveal(to);
  }

  /** Scrolls so the item at `index` is fully visible. */
  function reveal(index: number): void {
    if (!viewport) return;
    const top = Math.floor(index / columns) * rowHeight;
    if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + rowHeight > viewport.scrollTop + height)
      viewport.scrollTop = top + rowHeight - height;
  }

  // Once for each key, so later pages and edits leave the place to the person.
  let revealed: string | undefined;
  $effect(() => {
    if (revealKey === undefined) revealed = undefined;
    const at = revealKey === undefined ? undefined : indexOf.get(revealKey);
    if (at === undefined || revealed === revealKey || !viewport || !height)
      return;
    revealed = revealKey;
    untrack(() => {
      setActive(at);
      setAnchor(at);
      reveal(at);
    });
  });

  function toggle(index: number): void {
    const item = items[index];
    if (item === undefined) return;
    const k = key(item);
    setAnchor(index);
    select(chosen.has(k) ? selected.filter((s) => s !== k) : [...selected, k]);
  }

  function onkeydown(event: KeyboardEvent): void {
    // Alt+arrows and Alt+Home belong to the browser (Back, Home), or to `onkey`.
    if (event.altKey) {
      onkey?.(event, items[active]);
      return;
    }
    const mod = event.ctrlKey || event.metaKey;
    const page = pageRows * columns;
    const grid = columns > 1;
    const to = {
      ArrowUp: active - columns,
      ArrowDown: active + columns,
      ArrowLeft: grid ? active - 1 : undefined,
      ArrowRight: grid ? active + 1 : undefined,
      PageUp: active - page,
      PageDown: active + page,
      Home: 0,
      End: items.length - 1,
    }[event.key];

    if (
      to !== undefined &&
      event.key.startsWith("Arrow") &&
      (to < 0 || to >= items.length)
    ) {
      // At an edge an arrow stays put rather than moving sideways.
    } else if (to !== undefined) {
      moveTo(to, { extend: event.shiftKey, keep: mod });
    } else if (event.key === "Enter") {
      const item = items[active];
      if (item !== undefined) onactivate?.(item);
    } else if (event.key === " " && !typeAhead.running) {
      const item = items[active];
      // The owner may take a plain Space on a selected item; Mod+Space and Shift+Space select.
      const taken =
        item !== undefined &&
        !mod &&
        !event.shiftKey &&
        chosen.has(key(item)) &&
        onpreview?.(item, event) === true;
      if (!taken) {
        if (multiple) toggle(active);
        else moveTo(active);
      }
    } else if (multiple && mod && event.key.toLowerCase() === "a") {
      if (more !== undefined && onselectall) onselectall();
      else select(items.map(key));
    } else if (textOf && isTypeAheadKey(event)) {
      const match = typeAheadMatch(
        typeAhead.push(event.key),
        active,
        items.length,
        (i) => {
          const item = items[i];
          return item === undefined ? "" : textOf(item);
        },
      );
      if (match !== undefined) moveTo(match);
    } else {
      // Backspace in the middle of a type-ahead run corrects it rather than acting.
      if (!typeAhead.running) onkey?.(event, items[active]);
      return;
    }
    event.preventDefault();
  }

  /** The index of the item an event happened on, if any. */
  const indexAt = (event: Event): number | undefined => {
    const el = (event.target as Element).closest("[data-index]");
    return el ? Number(el.getAttribute("data-index")) : undefined;
  };

  function askMenu(element: Element, at: Point): boolean {
    const index = Number(element.getAttribute("data-index"));
    const item = items[index];
    if (item === undefined || !onmenu) return false;
    viewport?.focus({ preventScroll: true });
    setActive(index);
    return onmenu(item, at);
  }

  function onclick(event: MouseEvent): void {
    const index = indexAt(event);
    if (index === undefined) return;
    const from = anchor();
    setActive(index);
    if (multiple && event.shiftKey) select(keysBetween(from, index));
    else if (multiple && (event.ctrlKey || event.metaKey)) toggle(index);
    else moveTo(index);
  }
</script>

{#if items.length === 0 && empty && more === undefined}
  {@render empty()}
{:else}
  <div class="frame">
    <div
      bind:this={viewport}
      bind:clientHeight={height}
      bind:clientWidth={width}
      class="collection"
      role="listbox"
      tabindex="0"
      aria-label={label}
      aria-multiselectable={multiple || undefined}
      aria-activedescendant={items.length > 0
        ? `${id}-${String(active)}`
        : undefined}
      onscroll={() => {
        scrollTop = viewport?.scrollTop ?? 0;
      }}
      {onkeydown}
      use:itemMenu={{ items: "[data-index]", ask: askMenu }}
      {onclick}
      ondblclick={(event) => {
        const item = items[indexAt(event) ?? -1];
        if (item !== undefined) onactivate?.(item);
      }}
    >
      <div
        class="canvas"
        role="presentation"
        style:height="{(rows + (more === 'loading' ? 1 : 0)) * rowHeight}px"
      >
        {#each visible as { item, k, index } (k)}
          {const isSelected = $derived(chosen.has(k))}
          <div
            id="{id}-{index}"
            class="item"
            class:active={index === active}
            role="option"
            aria-selected={isSelected}
            aria-setsize={more === undefined ? items.length : -1}
            aria-posinset={index + 1}
            style:top="{Math.floor(index / columns) * rowHeight}px"
            style:left="{((index % columns) * 100) / columns}%"
            style:width="{100 / columns}%"
            style:height="{rowHeight}px"
            data-index={index}
            {@attach (el: HTMLElement) => {
              const cleanup = dragSource?.(el, item);
              return typeof cleanup === "function"
                ? (cleanup as () => void)
                : undefined;
            }}
          >
            {@render row(item, {
              selected: isSelected,
              active: index === active,
            })}
          </div>
        {/each}
        {#if more === "loading"}
          <div
            class="rest"
            aria-hidden="true"
            style:top="{rows * rowHeight}px"
            style:height="{rowHeight}px"
          >
            <Spinner label={texts.list.loadingMore} />
          </div>
        {/if}
      </div>
    </div>
    {#if more === "failed"}
      <div class="failed" role="alert">
        <span>{texts.list.moreFailed}</span>
        <Button variant="secondary" size="sm" onclick={() => onmore?.()}>
          {texts.problem.retry}
        </Button>
      </div>
    {/if}
  </div>
  <div class="announce" role="status">
    {multiple && count > 0 ? texts.list.selected(count) : ""}
  </div>
  {#if more !== undefined}
    <div class="announce" role="status">
      {more === "loading" ? texts.list.loadingMore : ""}
    </div>
  {/if}
{/if}

<style>
  .frame {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .rest {
    position: absolute;
    inset-inline: 0;
    display: grid;
    place-items: center;
  }
  .failed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-2) var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-block-start: 1px solid var(--line);
    font: var(--type-label);
  }
  .collection {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border-radius: var(--radius-sm);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .collection:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .canvas {
    position: relative;
  }
  .item {
    position: absolute;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    padding: 0 var(--space-3);
    border-radius: var(--radius-sm);
    cursor: default;
    user-select: none;
  }
  .item:hover {
    background: var(--surface-hover);
  }
  .item[aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .collection:focus-visible .active {
    box-shadow: var(--focus-ring);
  }
  .announce {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
