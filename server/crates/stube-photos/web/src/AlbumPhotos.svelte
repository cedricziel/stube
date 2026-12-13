<script lang="ts">
  import { onMount, tick } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import {
    createRemoveKeyHolder,
    listAlbumAssets,
    removeAnswer,
    removeFailure,
    removeFromAlbum,
    retriesWithSameKey,
    staleCursor,
    type RemoveAnswer,
  } from "./albums.ts";
  import PhotoTile from "./PhotoTile.svelte";
  import Viewer from "./Viewer.svelte";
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

  function view(asset: TimelineAsset): void {
    activeId = asset.id;
    viewerId = asset.id;
    viewerOpen = true;
  }

  /**
   * The removals asked for and not yet answered, by photo: one request per photo, whatever the
   * viewer does meanwhile (moves on, closes, opens again). Asking again for a photo that is pending
   * asks for nothing.
   */
  const pending = new SvelteSet<string>();
  /** One key per photo, kept while an answer may still be lost. */
  const removeKeys = new SvelteMap<string, ReturnType<typeof createRemoveKeyHolder>>();
  /** What the viewer is told while it is open; each one is said once. */
  let notice: { readonly message: string; readonly serial: number } | null = $state.raw(null);
  let noticeSerial = 0;

  /**
   * Asks for one photo to leave the album, once while it is pending. A retry sends the same key and
   * bytes; an answer the server stored, whatever it said, ends the key. The one message that comes
   * of it is said where the member can hear it (see `say`); an album that was left says nothing.
   */
  const left = (): boolean => controller.signal.aborted;

  async function remove(assetId: string): Promise<void> {
    if (pending.has(assetId) || left()) return;
    pending.add(assetId);
    const holder = removeKeys.get(assetId) ?? createRemoveKeyHolder();
    removeKeys.set(assetId, holder);
    const key = holder.keyFor(id, [assetId]);
    let answer: RemoveAnswer;
    try {
      const result = await removeFromAlbum(api, id, [assetId], key, controller.signal);
      holder.release(key);
      removeKeys.delete(assetId);
      answer = removeAnswer(result, assetId);
    } catch (error) {
      if (!retriesWithSameKey(error)) {
        holder.release(key);
        removeKeys.delete(assetId);
      }
      answer = removeFailure(error);
    }
    pending.delete(assetId);
    if (left()) return;
    if (answer.kind === "failed") say(answer.message);
    else await removed(assetId, answer.message);
  }

  /**
   * Says one message: in the viewer's status region while a viewer is open, as the page's region is
   * behind its modal dialog, and in the page's region when it is not.
   */
  function say(message: string): void {
    if (viewerOpen) notice = { message, serial: (noticeSerial += 1) };
    else onannounce(message);
  }

  /** The screen was left, or a viewer is on screen again: neither is for this screen to move focus in. */
  const notMine = (): boolean => controller.signal.aborted || viewerOpen;

  /**
   * The photo is out of the album: the grid drops it, the album is read again, and the listing is
   * read again behind it. A viewer that shows it moves to the next photo, else the one before, and
   * closes only when there is none; a viewer on another photo stays where it is. Focus moves here
   * only when no viewer is open and it was lost: it goes to the grid, or to the title when the album
   * is empty.
   */
  async function removed(assetId: string, message: string): Promise<void> {
    const at = items.findIndex((candidate) => candidate.id === assetId);
    const shown = viewerOpen && viewerId === assetId;
    items = items.filter((candidate) => candidate.id !== assetId);
    if (activeId === assetId) activeId = (items[at] ?? items[at - 1])?.id ?? null;
    if (shown) {
      const successor = items[at] ?? items[at - 1];
      if (successor) viewerId = successor.id;
      else viewerOpen = false;
    }
    onremoved?.();
    void revalidate();
    say(message);
    if (viewerOpen) return;
    await tick();
    if (notMine()) return;
    const held = document.activeElement;
    if (held !== null && held !== document.body) return;
    if (items.length > 0 && box?.isConnected) box.focus();
    else ontitle();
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
    if ((event.key === "Enter" || event.key === " ") && activeAsset) {
      event.preventDefault();
      view(activeAsset);
    } else onMoveKey(event);
  }

  function onClick(event: MouseEvent): void {
    const tile = (event.target as Element).closest("[role=option]");
    const asset = items.find((candidate) => tileId(candidate) === tile?.id);
    if (!asset) return;
    // The listbox holds the focus, whichever tile was pressed, so focus and the active photo agree.
    box?.focus();
    view(asset);
  }
</script>

<div class="photos" aria-busy={status === "loading" || undefined}>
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
    onremove={(asset: string) => void remove(asset)}
    removing={(asset: string) => pending.has(asset)}
    {notice}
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
