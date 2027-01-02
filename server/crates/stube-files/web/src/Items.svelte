<script lang="ts">
  import { onMount } from "svelte";
  import {
    EmptyState,
    GridView,
    Icon,
    LineHeights,
    ListView,
    type Point,
  } from "@stube/ui";
  import type { FileNode } from "./api.ts";
  import type { More } from "./listing.ts";
  import type { Previews } from "./previews.ts";
  import SharedCell from "./SharedCell.svelte";
  import type { RowSharing } from "./shared-column.ts";
  import {
    fontGrowth,
    type SortKey,
    type Formats,
    holds,
    iconOf,
    kindOf,
    SORTS,
  } from "./format.ts";
  import { filesTexts } from "./texts/files.ts";

  let {
    items,
    label,
    view,
    selected = $bindable([]),
    scrollTop = $bindable(0),
    sort,
    descending,
    onsort,
    onopen,
    onpreview,
    onkey,
    tapToOpen = false,
    onlongpress,
    onmenu,
    formats,
    showHidden = false,
    attach,
    emptyHint,
    sharing,
    onvisible,
    previews,
    note,
    came,
    reveal,
    more,
    onmore,
    onselectall,
  }: {
    /** Already filtered and sorted. */
    items: readonly FileNode[];
    label: string;
    view: "list" | "grid";
    selected?: readonly string[];
    /** How far the list is scrolled; a new list opens there. */
    scrollTop?: number;
    sort: SortKey;
    descending: boolean;
    onsort: (key: SortKey) => void;
    onopen: (item: FileNode) => void;
    /** Plain Space on a selected item; true when taken, else it keeps toggling the selection. */
    onpreview?: ((item: FileNode, event: KeyboardEvent) => boolean) | undefined;
    /** A key the list leaves alone, with the item focus is on. */
    onkey?:
      ((event: KeyboardEvent, item: FileNode | undefined) => void) | undefined;
    /** On a touch screen a tap opens; a double tap zooms instead of activating. */
    tapToOpen?: boolean;
    /** A press held on a row, which selects it and offers its actions; the tap after it opens nothing. */
    onlongpress?: ((item: FileNode, event: PointerEvent) => void) | undefined;
    /** Opens the menu of `item`; false when there is nothing to offer. Not for a held finger. */
    onmenu?: ((item: FileNode, at: Point) => boolean) | undefined;
    formats: Formats;
    /** Whether hidden entries count in what a folder holds. */
    showHidden?: boolean;
    /** Runs for each row's element, e.g. to make it draggable; a returned function cleans up. */
    attach?: ((el: HTMLElement, item: FileNode) => unknown) | undefined;
    /** Below "This folder is empty". */
    emptyHint?: string;
    /** With it the list has a Shared column; a row it leaves out is still loading. */
    sharing?: ReadonlyMap<string, RowSharing> | undefined;
    /** The rows in view, within all of them in the order shown. */
    onvisible?:
      | ((visible: readonly string[], order: readonly string[]) => void)
      | undefined;
    /** With it a file in view shows its preview, with its icon at the corner. */
    previews?: Previews | undefined;
    /** Said under a row's name, in place of its date and size on a narrow list. */
    note?: ((item: FileNode) => string | undefined) | undefined;
    /**
     * What the window showed before this list. With it the list takes the focus that the change
     * of view lost, on that entry if it has it.
     */
    came?: string | undefined;
    /** An entry to scroll to once it is listed. */
    reveal?: string | undefined;
    /** Set while the folder has rows that are not loaded yet. */
    more?: More | undefined;
    onmore?: (() => void) | undefined;
    onselectall?: (() => void) | undefined;
  } = $props();

  const t = filesTexts();

  let host: HTMLDivElement | undefined = $state();

  onMount(() => {
    if (came === undefined || !host) return;
    const focused = (host.getRootNode() as Document | ShadowRoot).activeElement;
    if (focused && focused !== document.body) return;
    const list = host.querySelector<HTMLElement>("[role=listbox]");
    list?.focus({ preventScroll: true });
    list?.querySelector(`[data-node="${came}"]`)?.scrollIntoView({
      block: "nearest",
    });
  });

  let height = $state(0);
  let width = $state(0);
  /** What a line of text needs now; more when the text is large. */
  let body = $state(0);
  let meta = $state(0);
  /** The name and the line under it. */
  const rowHeight = $derived(Math.max(48, body + meta + 8));
  /** Until the width is known the rows need some height, or the list forgets where it was. */
  const room = $derived(width || 400);
  /** What a scrollbar may take; with it or without, the columns below fit. */
  const BAR = 20;
  /** Fewer for large text, but always two. */
  const columns = $derived(
    Math.max(2, Math.floor((room - BAR) / Math.max(200, 5.8 * body))),
  );
  /** The height of a picture that fills its cell less 12 px on each side. */
  const picture = $derived(0.75 * (room / columns - 24));
  /** The picture, two lines of the name, those of a note, with room for words that break early, and the gaps of `.tile`. */
  const tileHeight = $derived(
    picture +
      2 * body +
      16 +
      (items.some((item) => note?.(item))
        ? meta * Math.ceil((12 * meta) / (picture - meta))
        : 0),
  );
  /** Rows asked about beyond those in view, so a short scroll finds them known. */
  const AHEAD = 10;
  /** The list's own width under which it has one column, as the container query below. */
  const NARROW = 560;
  $effect(() => {
    if (!onvisible) return;
    const order = items.map((item) => item.id);
    // Where no Shared column shows, no row is asked about.
    if (view !== "list" || width / fontGrowth() < NARROW) {
      onvisible([], order);
      return;
    }
    const first = Math.max(0, Math.floor(scrollTop / rowHeight) - AHEAD);
    const last = Math.ceil((scrollTop + height) / rowHeight) + AHEAD;
    onvisible(order.slice(first, last), order);
  });

  /** A file's size, or what a folder holds. */
  const amount = (item: FileNode): string =>
    item.kind === "folder"
      ? holds(item, showHidden, t.folder)
      : formats.size(item.size);

  function ontap(event: MouseEvent): void {
    // A held press offers the actions; its click must not open as well.
    if (held) {
      held = false;
      return;
    }
    if (!tapToOpen || !(event.target instanceof Element)) return;
    const id =
      event.target.closest<HTMLElement>("[data-node]")?.dataset["node"];
    const item = items.find((candidate) => candidate.id === id);
    if (item) onopen(item);
  }

  /** How long a press is held to select, and how far it may wander and still count. */
  const LONG_PRESS_MS = 500;
  const LONG_PRESS_SLOP = 10;
  let holding:
    | {
        readonly x: number;
        readonly y: number;
        timer: ReturnType<typeof setTimeout>;
      }
    | undefined;
  /** A long press already acted, so the tap that follows opens nothing. */
  let held = false;
  /** A finger or pen is down: a press held there selects, so it asks for no menu. */
  let resting = false;

  function press(event: PointerEvent): void {
    letGo();
    held = false;
    resting = event.pointerType !== "mouse";
    if (!onlongpress || !resting) return;
    const id =
      event.target instanceof Element
        ? event.target.closest<HTMLElement>("[data-node]")?.dataset["node"]
        : undefined;
    const item = items.find((candidate) => candidate.id === id);
    if (!item) return;
    const { clientX: x, clientY: y } = event;
    holding = {
      x,
      y,
      timer: setTimeout(() => {
        holding = undefined;
        held = true;
        onlongpress(item, event);
      }, LONG_PRESS_MS),
    };
  }

  function letGo(): void {
    if (holding) clearTimeout(holding.timer);
    holding = undefined;
  }

  function lift(): void {
    resting = false;
    letGo();
  }

  /** A finger that moves is scrolling or dragging, not holding. */
  function wander(event: PointerEvent): void {
    if (!holding) return;
    if (
      Math.abs(event.clientX - holding.x) > LONG_PRESS_SLOP ||
      Math.abs(event.clientY - holding.y) > LONG_PRESS_SLOP
    )
      letGo();
  }

  // A list that goes away mid-press leaves no timer behind.
  $effect(() => () => {
    letGo();
  });

  const common = $derived({
    label,
    items,
    key: (item: FileNode) => item.id,
    textOf: (item: FileNode) => item.name,
    onactivate: onopen,
    onpreview,
    onkey,
    onmenu: (item: FileNode, at: Point) =>
      !resting && (onmenu?.(item, at) ?? false),
    selection: "multiple" as const,
    dragSource: attach,
    initialActiveKey: came,
    revealKey: reveal,
    more,
    onmore,
    onselectall,
  });
</script>

{#snippet face(item: FileNode, size: "md" | "lg")}
  {const src = $derived(previews?.url(item))}
  {#if src}
    <img
      class={["preview", { page: item.media_type === "application/pdf" }]}
      {src}
      alt=""
    />
    <span class="type" aria-hidden="true">
      <Icon name={iconOf(item)} size="sm" />
    </span>
  {:else}
    <Icon name={iconOf(item)} {size} />
  {/if}
{/snippet}

{#snippet empty()}
  <EmptyState
    icon="folder"
    title={t.folder.empty}
    description={emptyHint ?? t.folder.hint}
  />
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  bind:this={host}
  class={[
    `items ${view}`,
    {
      headed: view === "list" && items.length > 0,
      sharing: view === "list" && sharing !== undefined,
    },
  ]}
  bind:clientWidth={width}
  onclick={ontap}
  onpointerdown={press}
  onpointerup={lift}
  onpointercancel={lift}
  onpointermove={wander}
>
  <LineHeights bind:body bind:meta />
  {#if view === "list"}
    {#if items.length > 0}
      <div class="header" role="presentation">
        {#each SORTS as key (key)}
          {#if key === "modified" && sharing}
            <span class="column shared">{t.columns.shared}</span>
          {/if}
          <button
            type="button"
            class="column {key}"
            aria-label={t.sortBy[key]}
            aria-pressed={sort === key}
            onclick={() => {
              onsort(key);
            }}
          >
            {t.columns[key]}
            {#if sort === key}
              <Icon
                name={descending ? "chevron-down" : "chevron-up"}
                size="sm"
              />
            {/if}
          </button>
        {/each}
      </div>
    {/if}
    <div class="body" bind:clientHeight={height}>
      <ListView {...common} bind:selected bind:scrollTop {rowHeight} {empty}>
        {#snippet row(item: FileNode)}
          {const said = $derived(note?.(item))}
          <div class="row" data-node={item.id}>
            <span class="title">
              <span
                class="badge"
                data-tile={item.kind}
                aria-hidden="true"
                {@attach previews?.watch(item)}
              >
                {@render face(item, "md")}
              </span>
              <span class="names">
                <span class="name">{item.name}</span>
                <span class={["under", { noted: said }]}>
                  {said ??
                    [formats.day(item.modified_at), amount(item)]
                      .filter(Boolean)
                      .join(" · ")}
                </span>
              </span>
            </span>
            {#if sharing}
              <SharedCell sharing={sharing.get(item.id)} />
            {/if}
            <span class="meta modified">
              {formats.date(item.modified_at)}
            </span>
            <span class="meta size">{amount(item)}</span>
            <span class="spoken">{kindOf(item, t.kinds)}</span>
          </div>
        {/snippet}
      </ListView>
    </div>
  {:else}
    <div class="body">
      <GridView
        {...common}
        bind:selected
        bind:scrollTop
        cellWidth={(room - BAR) / columns}
        rowHeight={tileHeight}
        {empty}
      >
        {#snippet row(item: FileNode)}
          {const said = $derived(note?.(item))}
          <div class="tile" data-node={item.id}>
            <span
              class="glyph"
              data-tile={item.kind}
              {@attach previews?.watch(item)}
            >
              {@render face(item, "lg")}
            </span>
            <span class="name">{item.name}</span>
            {#if said}<span class="said">{said}</span>{/if}
            <span class="spoken">{kindOf(item, t.kinds)}</span>
          </div>
        {/snippet}
      </GridView>
    </div>
  {/if}
</div>

<style>
  /* The list's own width decides its columns: a sidebar and details narrow it too. */
  .items {
    container: items / inline-size;
    display: grid;
    grid-template-rows: 1fr;
    min-block-size: 0;
    block-size: 100%;
  }

  .headed {
    grid-template-rows: auto 1fr;
  }

  .body {
    min-block-size: 0;
  }

  .header,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 11rem 6rem;
    gap: var(--space-3);
    align-items: center;
    padding-inline: var(--space-3);
  }

  .sharing .header,
  .sharing .row {
    grid-template-columns: minmax(0, 1fr) 7rem 11rem 6rem;
  }

  .header {
    border-block-end: 1px solid var(--line);
  }

  .column {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-2) 0;
    border: 0;
    background: none;
    color: var(--ink-muted);
    font: var(--type-label);
    text-align: start;
  }

  .column.size {
    justify-content: end;
  }

  .column[aria-pressed="true"] {
    color: var(--ink);
  }

  /* Collection rows are flex items with their own padding. */
  .row {
    flex: 1;
    block-size: 100%;
    padding-inline: 0;
  }

  .title {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-inline-size: 0;
  }

  .badge {
    flex: none;
    inline-size: var(--space-8);
    block-size: var(--space-8);
  }

  .badge,
  .glyph {
    position: relative;
    display: grid;
    place-items: center;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
    color: var(--ink-muted);
  }

  [data-tile="folder"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  /* In the dark theme a grey on which both black and white lines on a transparent ground can be seen.
     It ends a pixel inside the picture, so that no line shows around one without transparent parts. */
  :is(.badge, .glyph):has(> .preview)::before {
    content: "";
    position: absolute;
    inset: 1px;
    border-radius: calc(var(--radius-md) - 1px);
    background: light-dark(transparent, #8c8c8c);
  }

  /* It fills the icon's place exactly, so no row moves when it arrives. */
  .preview {
    position: relative;
    inline-size: 100%;
    block-size: 100%;
    min-block-size: 0;
    border-radius: inherit;
    object-fit: cover;
  }

  /* The head of a letter tells which one it is. */
  .page {
    object-position: top;
  }

  /* It hangs over the corner, so that it hides little of a small picture and moves nothing. */
  .type {
    position: absolute;
    inset-block-end: calc(-1 * var(--space-1));
    inset-inline-end: calc(-1 * var(--space-2));
    box-sizing: border-box;
    display: grid;
    place-items: center;
    inline-size: var(--space-5);
    block-size: var(--space-5);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    color: var(--ink);
  }

  /* A large picture has room for it. */
  .glyph .type {
    inset: auto var(--space-1) var(--space-1) auto;
  }

  /* On a selected row the soft accent is the row's: the tile stands out from it. */
  :global([aria-selected="true"]) :is(.badge, .glyph) {
    background: var(--surface-raised);
  }

  .names {
    display: grid;
    min-inline-size: 0;
  }

  .under {
    display: none;
    overflow: hidden;
    color: var(--ink-muted);
    font: var(--type-meta);
    white-space: nowrap;
  }

  .under.noted {
    display: block;
    text-overflow: ellipsis;
  }

  /* Close to the name it is about. */
  .said {
    margin-block-start: calc(-1 * var(--space-1));
    hyphens: auto;
    overflow-wrap: anywhere;
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .spoken {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .name {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    overflow: hidden;
    color: var(--ink-muted);
    font: var(--type-meta);
    white-space: nowrap;
  }

  .size {
    text-align: end;
  }

  .tile {
    flex: 1;
    display: grid;
    /* Text wider than expected takes its room from the picture, never from the name. */
    grid-template-rows: minmax(0, auto);
    grid-auto-rows: max-content;
    align-content: start;
    gap: var(--space-1);
    box-sizing: border-box;
    min-inline-size: 0;
    block-size: 100%;
    padding-block: var(--space-2) var(--space-1);
    text-align: center;
  }

  .tile .name {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .glyph {
    aspect-ratio: 4 / 3;
    min-block-size: 0;
    inline-size: 100%;
    max-block-size: 100%;
  }

  .glyph > :global(svg) {
    inline-size: var(--space-10);
    block-size: var(--space-10);
  }

  /* A narrow list is one column, the date and size under the name. */
  @container items (inline-size < 560px) or (inline-size < 35rem) {
    .header {
      display: flex;
    }

    /* With one column left, the header only names the active sort. */
    .header .column:not([aria-pressed="true"]) {
      display: none;
    }

    .row,
    .sharing .row {
      grid-template-columns: minmax(0, 1fr);
    }

    .header .shared,
    .row > :global(.shared),
    .row .modified,
    .row .size {
      display: none;
    }

    .under {
      display: block;
    }
  }
</style>
