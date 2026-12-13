<script lang="ts">
  import { onMount, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner, Toolbar } from "@stube/ui";
  import {
    createRemoveKeyHolder,
    listAlbumAssets,
    removeAnswer,
    removeFailure,
    removeFromAlbum,
    removeSummary,
    retriesWithSameKey,
    staleCursor,
    type RemoveAnswer,
  } from "./albums.ts";
  import PhotoTile from "./PhotoTile.svelte";
  import Viewer from "./Viewer.svelte";
  import {
    empty as emptySelection,
    extend,
    prune,
    SELECTION_CAP,
    toggle as toggleInSelection,
    type Change,
    type Selection,
  } from "./selection.ts";
  import { gridGeometry, tileId, type TimelineAsset } from "./timeline.ts";

  /**
   * The photos of one album, as the server lists them (it leaves the caller's hidden photos and a
   * still's paired clip out; nothing is filtered or counted here). The screen is made for one
   * album: another album is another screen, so an answer for the one left has nowhere to go.
   */
  let {
    api,
    signal,
    id,
    openFile,
    onannounce,
    ontitle,
    onstale,
    canRemove = false,
    onremoved,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    id: string;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    onannounce: (message: string) => void;
    /** Takes focus to the album's title: its photo or its button is gone. */
    ontitle: () => void;
    /**
     * A cursor was refused: the album's sort may have changed elsewhere. The caller reads the album
     * again and answers `"changed"` (it said so, and replaces this screen with one for that sort),
     * `"same"` (this screen starts over and says so) or `"left"` (the member went elsewhere: this
     * screen says and does nothing).
     */
    onstale: () => Promise<"changed" | "same" | "left">;
    /** Whether the viewer offers "Remove from album": the album is the member's own. */
    canRemove?: boolean;
    /** A photo left the album: the album is read again for its revision and cover. */
    onremoved?: () => void;
  } = $props();

  let items: readonly TimelineAsset[] = $state([]);
  let nextCursor: string | null = $state(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);
  let moreArea: HTMLElement | undefined = $state();
  let box: HTMLElement | undefined = $state();
  /** The photo the listbox is on; by id, so a list that changes under it keeps it. */
  let activeId: string | null = $state(null);
  let viewerOpen = $state(false);
  let viewerId: string | null = $state(null);
  /** Counts the times the list was read again, so an open viewer reads its photo's details again. */
  let revalidations = $state(0);
  /** The cursor each loaded page was read with (`null` for the first), in order. */
  let cursors: readonly (string | null)[] = [];
  let width = $state(0);
  let baseRow = $state(192);
  let touchTarget = $state(44);
  const failed = new SvelteSet<string>();
  /** Select mode: a tile toggles into the selection instead of opening the viewer. */
  let selecting = $state(false);
  let selection: Selection = $state.raw(emptySelection);
  let announcedCount = 0;
  /** A removal of the selection is in flight; one request at a time. */
  let bulkBusy = $state(false);

  const controller = new AbortController();
  const stop = () => {
    controller.abort();
  };
  onMount(() => {
    signal.addEventListener("abort", stop);
    const token = (name: string): number | null => {
      const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
      return Number.isFinite(value) && value > 0 ? value : null;
    };
    baseRow = (token("--space-16") ?? 64) * 3;
    touchTarget = token("--touch-target") ?? 44;
    void load();
    return () => {
      signal.removeEventListener("abort", stop);
      stop();
    };
  });

  $effect(() => {
    const node = box;
    if (!node) return;
    const measure = () => {
      if (node.clientWidth > 0) width = node.clientWidth;
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(node);
    return () => {
      observer?.disconnect();
    };
  });

  // What the grid no longer holds leaves the selection.
  $effect(() => {
    if (selection.ids.size === 0) return;
    selection = prune(selection, new Set(items.map((item) => item.id)));
  });
  // The count is said whenever it changes while selecting; leaving the mode says it once itself.
  $effect(() => {
    if (!selecting) return;
    const size = selection.ids.size;
    if (size === announcedCount) return;
    announcedCount = size;
    onannounce(`${String(size)} selected`);
  });

  const geometry = $derived(gridGeometry(width || 960, baseRow, touchTarget));
  const active = $derived(Math.max(0, items.findIndex((candidate) => candidate.id === activeId)));
  const activeAsset = $derived(items[active]);
  const columns = $derived(geometry.columns);
  const rowHeight = $derived(geometry.rowHeight);

  /** A failure without a problem of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown, title: string): ProblemError =>
    error instanceof ProblemError && error.type !== "about:blank"
      ? error
      : new ProblemError(
          {
            type: "urn:stube:problem:internal",
            title: error instanceof ProblemError ? error.title : title,
            status: error instanceof ProblemError ? error.status : 500,
          },
          new Response(null, { status: 500 }),
        );

  /**
   * Counts the times the listing started over. A page asked for before is of a listing that is gone:
   * its answer, or its failure, is dropped.
   */
  let epoch = 0;
  /** A stale cursor is being recovered from; another one met meanwhile is part of the same recovery. */
  let recovering = false;

  async function load(): Promise<void> {
    const mine = ++epoch;
    status = "loading";
    problem = null;
    more = "idle";
    moreProblem = null;
    try {
      const first = await listAlbumAssets(api, id, null, controller.signal);
      if (mine !== epoch) return;
      items = first.items;
      nextCursor = first.nextCursor;
      cursors = [null];
      activeId = null;
      status = "ready";
    } catch (error) {
      if (controller.signal.aborted || mine !== epoch) return;
      problem = asProblem(error, "The photos could not be loaded");
      status = "error";
    }
  }

  /**
   * Starts over from the first page after a cursor was refused, once. The album is read again
   * first: a sort that changed replaces this screen; the same sort means the cursor is lost for
   * another reason, and the first page is read here. A failure of that read is shown as any other,
   * and its retry reads the first page, never the cursor.
   */
  async function recover(): Promise<void> {
    if (recovering) return;
    recovering = true;
    const holdsFocus = moreArea?.contains(document.activeElement) ?? false;
    epoch += 1;
    try {
      const outcome = await onstale();
      if (outcome === "left") return;
      if (outcome === "same" && !controller.signal.aborted) {
        onannounce("Showing this album from the start.");
        // This screen is read again, and the button focus is on goes with its pages: the title
        // takes the focus if it is still there. A viewer that is open keeps it, and keeps open.
        if (holdsFocus && moreArea?.contains(document.activeElement)) ontitle();
      }
      await tick();
      if (controller.signal.aborted) return;
      await load();
    } finally {
      recovering = false;
    }
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null || recovering) return;
    more = "loading";
    moreProblem = null;
    const cursor = nextCursor;
    const mine = epoch;
    try {
      const next = await listAlbumAssets(api, id, cursor, controller.signal);
      if (mine !== epoch) return;
      const holdsFocus = moreArea?.contains(document.activeElement) ?? false;
      // A page can repeat a photo that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      items = [...items, ...next.items.filter((item) => !shown.has(item.id))];
      nextCursor = next.nextCursor;
      cursors = [...cursors, cursor];
      more = "idle";
      if (holdsFocus && next.nextCursor === null) {
        await tick();
        if (controller.signal.aborted) return;
        ontitle();
        onannounce("All photos shown");
      }
    } catch (error) {
      if (controller.signal.aborted || mine !== epoch) return;
      if (staleCursor(error)) {
        void recover();
        return;
      }
      moreProblem = asProblem(error, "More photos could not be loaded");
      more = "error";
      onannounce("Couldn't load more photos");
    }
  }

  /** Scrolls the active photo's tile into view. */
  async function reveal(): Promise<void> {
    await tick();
    const asset = items[active];
    const node = asset ? document.getElementById(tileId(asset)) : null;
    // A scroller that cannot scroll a tile into view (a test document) has nothing to do.
    if (node && "scrollIntoView" in node) node.scrollIntoView({ block: "nearest" });
  }

  async function moveTo(index: number): Promise<void> {
    activeId = items[Math.max(0, Math.min(items.length - 1, index))]?.id ?? null;
    await reveal();
  }

  /** The photo the member points at: select mode toggles it, a Shift press extends the range. */
  function pick(asset: TimelineAsset, shift: boolean): void {
    if (shift) {
      choose(extend(selection, items.map((item) => item.id), asset.id));
    } else choose(toggleInSelection(selection, asset.id));
  }

  function view(asset: TimelineAsset): void {
    activeId = asset.id;
    viewerId = asset.id;
    viewerOpen = true;
  }

  /** One key per photo removed, kept while an answer may still be lost. */
  const removeKeys = createRemoveKeyHolder();

  /**
   * Asks for one photo to leave the album. Nothing shown changes here: the viewer that asked calls
   * `removed` once it has put its own state in order. A retry sends the same key and bytes; an answer
   * the server stored, whatever it said, ends the key.
   */
  async function remove(assetId: string): Promise<RemoveAnswer> {
    const key = removeKeys.keyFor(id, [assetId]);
    try {
      const result = await removeFromAlbum(api, id, [assetId], key, controller.signal);
      removeKeys.release(key);
      return removeAnswer(result, assetId);
    } catch (error) {
      if (!retriesWithSameKey(error)) removeKeys.release(key);
      return removeFailure(error);
    }
  }

  /** The screen was left, or a viewer is on screen again: neither is for this screen to move focus in. */
  const notMine = (): boolean => controller.signal.aborted || viewerOpen;

  /**
   * The photo is out of the album: the grid drops it, the album is read again, and the listing is
   * read again behind it. Focus is only moved here when no viewer is open (one that is open keeps its
   * own); what was said is said here only when the viewer was not showing that photo, as it says it.
   */
  async function removed(assetId: string, answer: RemoveAnswer): Promise<void> {
    if (controller.signal.aborted) return;
    const inViewer = viewerOpen && viewerId === assetId;
    const at = items.findIndex((candidate) => candidate.id === assetId);
    items = items.filter((candidate) => candidate.id !== assetId);
    if (activeId === assetId) activeId = (items[at] ?? items[at - 1])?.id ?? null;
    onremoved?.();
    void revalidate();
    if (!inViewer) onannounce(answer.message);
    if (viewerOpen) return;
    await tick();
    if (notMine()) return;
    const held = document.activeElement;
    if (held !== null && held !== document.body) return;
    if (items.length > 0 && box?.isConnected) box.focus();
    else ontitle();
  }

  function choose(change: Change): void {
    if (change.refused) onannounce(`You can select up to ${String(SELECTION_CAP)} photos`);
    else selection = change.selection;
  }

  /** Every way out of select mode says "0 selected" once, from an empty selection too. */
  function leaveSelecting(announceExit = true): void {
    const was = selecting;
    selecting = false;
    selection = emptySelection;
    announcedCount = 0;
    // A control that went with the mode may have held the focus; the grid takes it.
    void tick().then(() => {
      const held = document.activeElement;
      if ((!held || held === document.body) && !viewerOpen) box?.focus();
    });
    if (was && announceExit) onannounce("0 selected");
  }

  /** One key per selection removed, kept while an answer may still be lost. */
  const bulkKeys = createRemoveKeyHolder();
  let bulkRun = 0;
  let bar: HTMLElement | undefined = $state();

  /**
   * Takes the selected photos out of the album in one request. Only what was sent leaves the
   * selection, so a choice made meanwhile stays; a failure changes nothing but what is said, and the
   * same selection tried again sends the same key and bytes. The answer is the news: the photos it
   * names (removed, or not found in the album) leave the grid, and the summary is made from it.
   */
  async function removeSelected(): Promise<void> {
    if (bulkBusy || selection.ids.size === 0) return;
    const sent = [...selection.ids];
    const run = ++bulkRun;
    const key = bulkKeys.keyFor(id, sent);
    const current = (): boolean => !controller.signal.aborted && run === bulkRun;
    bulkBusy = true;
    try {
      const result = await removeFromAlbum(api, id, sent, key, controller.signal);
      bulkKeys.release(key);
      if (!current()) return;
      bulkBusy = false;
      const accounted = new Set([...result.removed, ...result.skipped.map((skipped) => skipped.id)]);
      await dropped(accounted);
      onannounce(removeSummary(result));
    } catch (error) {
      if (!retriesWithSameKey(error)) bulkKeys.release(key);
      if (!current()) return;
      bulkBusy = false;
      onannounce(removeFailure(error).message);
    }
  }

  /**
   * The photos leave the grid and the selection; focus goes to the nearest photo that stays (or the
   * title when none does) unless the member has put it somewhere else on purpose.
   */
  async function dropped(gone: ReadonlySet<string>): Promise<void> {
    const at = Math.max(0, items.findIndex((candidate) => candidate.id === activeId));
    const survivors = items.filter((candidate) => !gone.has(candidate.id));
    // The nearest photo that stays: the one after the active one, else the one before it.
    const before = items.slice(0, at).reverse().find((candidate) => !gone.has(candidate.id));
    const after = items.slice(at).find((candidate) => !gone.has(candidate.id));
    const held = document.activeElement;
    const mine =
      !held || held === document.body || bar?.contains(held) === true || box?.contains(held) === true;
    items = survivors;
    activeId = (after ?? before)?.id ?? null;
    selection = prune(selection, new Set(survivors.map((item) => item.id)));
    if (selecting && selection.ids.size === 0) leaveSelecting(false);
    else announcedCount = selection.ids.size;
    onremoved?.();
    void revalidate();
    await tick();
    if (controller.signal.aborted || viewerOpen || !mine) return;
    if (survivors.length > 0 && box?.isConnected) {
      box.focus();
      void reveal();
    } else ontitle();
  }

  /** Counts the re-reads started; only the latest one may replace what is shown. */
  let revalidation = 0;

  /** Reads every page that is shown again, after a write that may have taken a photo out. */
  async function revalidate(): Promise<void> {
    const used = cursors;
    const generation = ++revalidation;
    const mine = epoch;
    const fresh: TimelineAsset[] = [];
    const seen = new SvelteSet<string>();
    let last: string | null = null;
    try {
      for (const cursor of used) {
        const next = await listAlbumAssets(api, id, cursor, controller.signal);
        for (const asset of next.items)
          if (!seen.has(asset.id)) {
            seen.add(asset.id);
            fresh.push(asset);
          }
        last = next.nextCursor;
      }
    } catch (error) {
      // What is shown stays; the next write or a retry reads again. A cursor that is refused is
      // never going to work again: the listing starts over.
      if (
        staleCursor(error) &&
        !controller.signal.aborted &&
        cursors === used &&
        generation === revalidation &&
        mine === epoch
      )
        void recover();
      return;
    }
    if (controller.signal.aborted || cursors !== used || generation !== revalidation || mine !== epoch)
      return;
    items = fresh;
    nextCursor = last;
    revalidations += 1;
  }

  /** The viewer closed: the grid takes focus on the photo it was on, or the title if that is gone. */
  function viewerClosed(): void {
    if (controller.signal.aborted) return;
    const shown = items.find((candidate) => candidate.id === viewerId);
    if (shown && box?.isConnected) {
      activeId = shown.id;
      box.focus();
      void reveal();
    } else ontitle();
  }

  function onMoveKey(event: KeyboardEvent): void {
    const target: Record<string, number> = {
      ArrowRight: active + 1,
      ArrowLeft: active - 1,
      ArrowDown: active + columns,
      ArrowUp: active - columns,
      Home: 0,
      End: items.length - 1,
    };
    const index = target[event.key];
    if (index === undefined) return;
    event.preventDefault();
    void moveTo(index);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === " " && selecting && activeAsset) {
      event.preventDefault();
      pick(activeAsset, false);
    } else if ((event.key === "Enter" || event.key === " ") && activeAsset) {
      event.preventDefault();
      view(activeAsset);
    } else {
      const before = activeAsset?.id ?? null;
      onMoveKey(event);
      // With Shift the selection grows from the anchor to the photo the arrow reached; the photo
      // the member was on begins it when there is no anchor yet.
      if (selecting && event.shiftKey && event.defaultPrevented && activeAsset)
        choose(extend(selection, items.map((item) => item.id), activeAsset.id, selection.anchor ?? before));
    }
  }

  // Esc leaves select mode and drops the selection, unless the viewer is the one that is open: its
  // Esc is its own.
  function onPageKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !selecting || viewerOpen) return;
    if ((event.target as Element).closest("dialog")) return;
    event.preventDefault();
    leaveSelecting();
  }

  function onClick(event: MouseEvent): void {
    const tile = (event.target as Element).closest("[role=option]");
    const asset = items.find((candidate) => tileId(candidate) === tile?.id);
    if (!asset) return;
    // The listbox holds the focus, whichever tile was pressed, so focus and the active photo agree.
    box?.focus();
    if (selecting) {
      activeId = asset.id;
      pick(asset, event.shiftKey);
    } else view(asset);
  }
</script>

<!-- Esc leaves select mode wherever on this screen the focus is; the viewer's own Esc is its own. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="photos" aria-busy={status === "loading" || undefined} onkeydown={onPageKeydown}>
  {#if status === "ready" && canRemove && items.length > 0}
    <div class="select">
      <Button
        aria-pressed={selecting}
        onclick={() => {
          if (selecting) leaveSelecting();
          else selecting = true;
        }}>Select</Button
      >
    </div>
  {/if}
  {#if selecting && selection.ids.size > 0}
    <div class="selection-bar" bind:this={bar}>
      <Toolbar label="Selection">
        <span class="selection-count">{selection.ids.size} selected</span>
        <Button loading={bulkBusy} onclick={() => void removeSelected()}>Remove from album</Button>
      </Toolbar>
    </div>
  {/if}
  {#if status === "loading"}
    <div class="state"><Spinner label="Loading photos" /></div>
  {:else if status === "error" && problem}
    <div class="state"><ProblemView {problem} onretry={load} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState icon="photos" title="No photos in this album yet" description="Photos added to it show up here." />
    </div>
  {:else}
    <div
      bind:this={box}
      class="grid"
      role="listbox"
      aria-label="Photos in this album"
      aria-multiselectable={selecting ? "true" : undefined}
      aria-activedescendant={activeAsset ? tileId(activeAsset) : undefined}
      tabindex="0"
      style:height="{Math.ceil(items.length / columns) * rowHeight}px"
      onkeydown={onKeydown}
      onclick={onClick}
    >
      {#each items as asset, index (asset.id)}
        <PhotoTile
          {asset}
          {api}
          {failed}
          top={Math.floor(index / columns) * rowHeight}
          left={((index % columns) * 100) / columns}
          width={100 / columns}
          height={rowHeight}
          active={index === active}
          picked={selecting && selection.ids.has(asset.id)}
          {selecting}
        />
      {/each}
    </div>
    {#if more === "error" && moreProblem}
      <p class="more-problem">{moreProblem.title}</p>
    {/if}
    {#if nextCursor !== null}
      <div class="more" bind:this={moreArea}>
        <Button loading={more === "loading"} onclick={showMore}>Show more photos</Button>
      </div>
    {/if}
  {/if}
  <Viewer
    bind:open={viewerOpen}
    bind:assetId={viewerId}
    {items}
    {api}
    view="album"
    refresh={revalidations}
    {openFile}
    canDownload={true}
    canChangeState={true}
    {canRemove}
    onremove={remove}
    onremoved={removed}
    onstate={revalidate}
    {onannounce}
    {signal}
    onclose={viewerClosed}
  />
</div>

<style>
  .photos {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .state {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .grid {
    position: relative;
    outline: none;
  }
  .selection-count {
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .more {
    display: flex;
    justify-content: center;
  }
  .more-problem {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
