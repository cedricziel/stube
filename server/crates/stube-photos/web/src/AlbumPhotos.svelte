<script lang="ts">
  import { ALBUM_MS, keepFresh } from "./fresh.ts";
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    focusedElement,
    itemMenu,
    Menu,
    LineHeights,
    ProblemView,
    RadioGroup,
    Spinner,
    type Point,
  } from "@stube/ui";
  import { bulkSummary, writeState } from "./bulk.ts";
  import {
    allowedOf,
    asksToFavourite,
    menuLabel,
    menuOf,
    type DownloadControl,
    type ItemAction,
  } from "./item-actions.ts";
  import {
    coverEdit,
    createEditKeyHolder,
    createRemoveKeyHolder,
    listAlbumAssets,
    listFirstAssets,
    type Visit,
    type AlbumTotals,
    removeFromAlbum,
    retriesWithSameKey,
    stamp,
    staleCursor,
    updateAlbum,
    type AlbumDetail,
    type RemoveAnswer,
  } from "./albums.ts";
  import {
    bulkRemoveFailure,
    coverFailure,
    removeAnswer,
    removeFailure,
    removeSummary,
  } from "./album-photo-text.ts";
  import { albumPhotosTexts } from "./texts/album-photos-en.ts";
  import { photosTexts } from "./texts/index.ts";
  import AddToAlbum from "./AddToAlbum.svelte";
  import Download from "./Download.svelte";
  import MorePhotos from "./MorePhotos.svelte";
  import { showInFiles } from "./asset.ts";
  import DayHeading from "./DayHeading.svelte";
  import { linkSharing } from "./link-share.ts";
  import PhotoLink from "./PhotoLink.svelte";
  import PhotoTile from "./PhotoTile.svelte";
  import SelectionBar from "./SelectionBar.svelte";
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
  import { corners, layoutMonth, neighbour } from "./rows.ts";
  import { dayHead, tileId, type TimelineAsset } from "./timeline.ts";
  import { hasDays, keepDays, prefersDays } from "./album-days.ts";
  import { callerId } from "./members.ts";

  /** How close to the last loaded photo the viewer gets before more are asked for. */
  const AHEAD = 10;

  const windowTexts = photosTexts();
  const texts = albumPhotosTexts();
  /**
   * The photos of one album, as the server lists them (it leaves the caller's hidden photos and a
   * still's paired clip out; nothing is filtered or counted here). The screen is made for one
   * album: another album is another screen, so an answer for the one left has nowhere to go.
   */
  let {
    api,
    signal,
    id,
    sort,
    openFile,
    onannounce,
    ontoast,
    ontitle,
    onstale,
    empty,
    mayRemove,
    isOwn,
    addedBy,
    onremovalstart,
    onremovalsettled,
    onremoved,
    canSetCover = false,
    canAdd = false,
    canDownload = false,
    locale,
    albumRevision = 0,
    onrefresh,
    onshown,
    visit,
    oncount,
    oncovered,
    beside,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    id: string;
    /** The album's order; only one by date can be shown day by day. */
    sort: string;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    onannounce: (message: string) => void;
    /** Shows a short notice the host draws and reads out. */
    ontoast: (message: string) => void;
    /** Takes focus to the album's title: its photo or its button is gone. */
    ontitle: () => void;
    /**
     * A cursor was refused: the album's sort may have changed elsewhere. The caller reads the album
     * again and answers `"changed"` (it said so, and replaces this screen with one for that sort),
     * `"same"` (this screen starts over and says so) or `"left"` (the member went elsewhere: this
     * screen says and does nothing).
     */
    onstale: () => Promise<"changed" | "same" | "left">;
    /** Stands at the start of the line that Select ends. */
    beside?: Snippet | undefined;
    /** What an album without photos says. */
    empty: string;
    /** Whether the member may take a photo out: any from an album of their own, else what they added. */
    mayRemove: (asset: TimelineAsset) => boolean;
    /** Whether a photo is the member's: its own state (favourite, archive) is then theirs to change. */
    isOwn: (asset: TimelineAsset) => boolean;
    /** Who added a photo, in the words for them; null where that is not worth saying. */
    addedBy: (asset: TimelineAsset) => string | null;
    /**
     * A removal request is sent, and `onremovalsettled` follows when it is answered or fails, also
     * when the album was left meanwhile: the request runs on the section's signal, not this screen's.
     * `changed` is true when it may have taken photos out (it said so, or its outcome is unknown),
     * so the list's count is read again.
     */
    onremovalstart?: ((albumId: string) => void) | undefined;
    onremovalsettled?:
      ((albumId: string, changed: boolean) => void) | undefined;
    /** A photo left the album: the album is read again for its revision and cover. */
    onremoved?: () => void;
    /** Whether the viewer offers "Set as album cover": the album is the member's own. */
    canSetCover?: boolean;
    /** Whether the selection can go into another album, and be downloaded. */
    canAdd?: boolean;
    canDownload?: boolean;
    locale?: string | undefined;
    /** The revision of the album as the screen last read it. */
    albumRevision?: number;
    /** Reads the album again, once a cover change was refused as stale; `null` when it could not be read. */
    onrefresh?: () => Promise<AlbumDetail | null>;
    /** The photos are on screen: after the first page, and when others added more to them. */
    onshown?: () => void;
    /** What this visit of the album counts as new from; it outlives this list of its photos. */
    visit: Visit;
    /** How many photos are listed, once the first page is in and whenever that changes. */
    oncount?: (
      items: readonly TimelineAsset[],
      whole: boolean,
      totals: AlbumTotals | null,
    ) => void;
    /** The album's words changed by a cover change: `sentAt` is when the request was sent. */
    oncovered?: (album: AlbumDetail, sentAt: number) => void;
  } = $props();

  let items: readonly TimelineAsset[] = $state([]);
  let nextCursor: string | null = $state(null);
  /** What the whole album holds, as the latest first page said. */
  let totals: AlbumTotals | null = $state.raw(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);
  $effect(() => {
    if (status === "ready") oncount?.(items, nextCursor === null, totals);
  });
  let moreArea: HTMLElement | undefined = $state();
  let box: HTMLElement | undefined = $state();
  /** The photo the listbox is on; by id, so a list that changes under it keeps it. */
  let activeId: string | null = $state(null);
  let viewerOpen = $state(false);
  let viewerId: string | null = $state(null);
  /** Counts the times the list was read again, so an open viewer reads its photo's details again. */
  let revalidations = $state(0);
  /** Counts the pages put on screen: a re-read that began before one of them is dropped. */
  let pages = 0;
  /** A cursor was refused, and no page has come since: another refusal is not recovered from by itself. */
  let refused = false;
  /** Select mode: a tile toggles into the selection instead of opening the viewer. */
  let selecting = $state(false);
  let selection: Selection = $state.raw(emptySelection);
  let announcedCount = 0;
  /** A removal of the selection is in flight; one request at a time. */
  let bulkBusy = $state(false);
  /**
   * The photos this screen has taken out, so a page or a re-read that was asked for before the
   * removal and answers after it cannot bring one back. One that is still listed, under the name of
   * someone else who added it too, stays.
   */
  const taken = new SvelteSet<string>();
  const untaken = (list: readonly TimelineAsset[]): readonly TimelineAsset[] =>
    taken.size === 0
      ? list
      : list.filter((asset) => !taken.has(asset.id) || !mayRemove(asset));
  let width = $state(0);
  /** `--space-16`, which the row height is counted in. */
  let spaceUnit = $state(64);
  const failed = new SvelteSet<string>();

  /** Reads the album again where nothing else is at work on it; false when the read failed. */
  async function refresh(returned: boolean): Promise<boolean> {
    if (status !== "ready") return true;
    if (bulkBusy || recovering || pending.size > 0 || more === "loading")
      return true;
    return revalidate(returned ? "all" : "start");
  }

  const controller = new AbortController();
  const stop = () => {
    controller.abort();
  };
  onMount(() => {
    signal.addEventListener("abort", stop);
    const token = (name: string): number | null => {
      const value = Number.parseFloat(
        getComputedStyle(document.documentElement).getPropertyValue(name),
      );
      return Number.isFinite(value) && value > 0 ? value : null;
    };
    spaceUnit = token("--space-16") ?? 64;
    void load();
    const stopFresh = keepFresh(refresh, ALBUM_MS);
    return () => {
      stopFresh();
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
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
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
    onannounce(windowTexts.selection.count(size));
  });

  const account = callerId();
  let byDay = $state(prefersDays(account));
  const daysOffered = $derived.by(
    () => status === "ready" && hasDays(sort, items, totals),
  );
  const grouped = $derived(byDay && daysOffered);
  /** A line of body text in px; 0 until it is measured. */
  let line = $state(0);
  const heading = $derived(grouped ? dayHead(spaceUnit, line) : 0);
  /** Rows as the timeline draws them, squares where the grid is narrow. */
  const laid = $derived(
    layoutMonth(items, {
      width: width || 960,
      target: spaceUnit * 2.75,
      gap: spaceUnit / 16,
      heading,
      square: width > 0 && width < 720,
      flat: !grouped,
    }),
  );
  /** The cover says the years an album is from; with several, each day says its own. */
  const years = $derived(
    new Set(laid.days.map((day) => day.date.slice(0, 4))).size > 1,
  );
  const active = $derived(
    Math.max(
      0,
      items.findIndex((candidate) => candidate.id === activeId),
    ),
  );
  const activeAsset = $derived(items[active]);
  const viewed = $derived(items.find((candidate) => candidate.id === viewerId));
  /** What the whole album holds, for a screen reader while not all of it is here. */
  const whole = $derived.by(() =>
    totals ? Math.max(items.length, totals.photos + totals.videos) : -1,
  );

  // The viewer walks the photos that are loaded: the next ones come before it reaches the last.
  $effect(() => {
    if (!viewerOpen || more !== "idle" || nextCursor === null) return;
    const at = items.findIndex((candidate) => candidate.id === viewerId);
    if (at >= items.length - AHEAD) untrack(() => void showMore());
  });
  /** With more to do than removing, every photo can be picked. */
  const wide = $derived(canAdd || canDownload);
  const pickable = $derived(wide ? items : items.filter(mayRemove));
  const chosen = $derived(items.filter((asset) => selection.ids.has(asset.id)));
  const othersChosen = $derived(chosen.some((asset) => !mayRemove(asset)));
  const notMineChosen = $derived(chosen.some((asset) => !isOwn(asset)));
  /** Why an action is disabled for this choice, empty when none is. */
  const reason = $derived(
    othersChosen
      ? canAdd
        ? texts.onlyOwn.addOrRemove
        : texts.onlyOwn.remove
      : canAdd && notMineChosen
        ? texts.onlyOwn.add
        : "",
  );
  /** The reason's line is held open where one may appear, so that picking moves no photo. */
  const mayNeedReason = $derived(
    wide &&
      items.some((asset) => !mayRemove(asset) || (canAdd && !isOwn(asset))),
  );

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
      const first = await listFirstAssets(api, id, visit, controller.signal);
      if (mine !== epoch) return;
      items = untaken(first.items);
      nextCursor = first.nextCursor;
      totals = first.totals;
      pages += 1;
      activeId = null;
      status = "ready";
      onshown?.();
    } catch (error) {
      if (controller.signal.aborted || mine !== epoch) return;
      problem = asProblem(error, texts.loadFailed);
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
    const holdsFocus = moreArea?.contains(focusedElement()) ?? false;
    epoch += 1;
    try {
      const outcome = await onstale();
      if (outcome === "left") return;
      if (outcome === "same" && !controller.signal.aborted) {
        onannounce(texts.restarted);
        // This screen is read again, and the button focus is on goes with its pages: the title
        // takes the focus if it is still there. A viewer that is open keeps it, and keeps open.
        if (holdsFocus && moreArea?.contains(focusedElement())) ontitle();
      }
      await tick();
      if (controller.signal.aborted) return;
      await load();
    } finally {
      recovering = false;
    }
  }

  async function showMore(again = false): Promise<void> {
    if (more === "loading" || nextCursor === null || recovering) return;
    more = "loading";
    moreProblem = null;
    const cursor = nextCursor;
    const mine = epoch;
    try {
      const next = await listAlbumAssets(api, id, cursor, controller.signal);
      if (mine !== epoch) return;
      const holdsFocus = moreArea?.contains(focusedElement()) ?? false;
      // A page can repeat a photo that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      items = [
        ...items,
        ...untaken(next.items).filter((item) => !shown.has(item.id)),
      ];
      nextCursor = next.nextCursor;
      pages += 1;
      refused = false;
      more = "idle";
      if (holdsFocus) {
        // "Try again" goes: the person reads on at the first photo it brought.
        activeId = items[shown.size]?.id ?? activeId;
        box?.focus({ preventScroll: true });
        await reveal();
      }
    } catch (error) {
      if (controller.signal.aborted || mine !== epoch) return;
      if (staleCursor(error) && (again || !refused)) {
        refused = true;
        await recover();
        return;
      }
      moreProblem = asProblem(error, texts.moreFailed);
      more = "error";
      say(texts.moreFailedSaid);
    }
  }

  /** Scrolls the active photo's tile into view. */
  async function reveal(): Promise<void> {
    await tick();
    const asset = items[active];
    const node = asset ? document.getElementById(tileId(asset)) : null;
    // A scroller that cannot scroll a tile into view (a test document) has nothing to do.
    if (node && "scrollIntoView" in node)
      node.scrollIntoView({ block: "nearest" });
  }

  async function moveTo(index: number): Promise<void> {
    activeId =
      items[Math.max(0, Math.min(items.length - 1, index))]?.id ?? null;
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
  const removeKeys = new SvelteMap<
    string,
    ReturnType<typeof createRemoveKeyHolder>
  >();
  /** What the viewer is told while it is open; each one is said once. */
  let notice: { readonly message: string; readonly serial: number } | null =
    $state.raw(null);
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
    let changed: boolean;
    const settled = onremovalsettled;
    const album = id;
    const own = items.every((item) => item.id !== assetId || isOwn(item));
    onremovalstart?.(album);
    try {
      const result = await removeFromAlbum(api, id, [assetId], key, signal);
      holder.release(key);
      removeKeys.delete(assetId);
      answer = removeAnswer(result, assetId, own, texts);
      changed = result.removed.length > 0;
    } catch (error) {
      changed = retriesWithSameKey(error);
      if (!changed) {
        holder.release(key);
        removeKeys.delete(assetId);
      }
      answer = removeFailure(error, texts);
    }
    pending.delete(assetId);
    settled?.(album, changed);
    if (left()) return;
    if (answer.kind === "failed") shout(answer.message);
    else await removed(assetId, answer.message);
  }

  /** A cover change is pending: one per album, kept while the viewer closes and opens again. */
  let coverPending = $state(false);
  /** One key per revision and edit, kept while an answer may still be lost. */
  const coverKeys = createEditKeyHolder();

  /**
   * Makes one photo the album's cover, once while a change is pending (of any photo: the album has
   * one cover). A retry after a failure with no answer sends the same key and bytes; an answer the
   * server stored ends the key. A refusal as stale reads the album again, says the album changed
   * elsewhere and sends nothing more: the member decides again with the album as it is now, and a
   * newer cover is never overwritten by a choice made against an older album. The one message that
   * comes of it is said where the member can hear it (see `say`); an album that was left says
   * nothing, and focus is never moved.
   */
  async function setCover(photo: string): Promise<void> {
    if (!canSetCover || coverPending || left()) return;
    coverPending = true;
    try {
      await sendCover(photo);
    } finally {
      coverPending = false;
    }
  }

  async function sendCover(photo: string): Promise<void> {
    const edit = coverEdit(photo);
    const key = coverKeys.keyFor(id, albumRevision, edit);
    const sentAt = stamp();
    try {
      const saved = await updateAlbum(
        api,
        id,
        albumRevision,
        edit,
        key,
        controller.signal,
      );
      coverKeys.release(key);
      if (left()) return;
      oncovered?.(saved, sentAt);
      say(texts.coverSet);
    } catch (error) {
      if (left()) return;
      if (!retriesWithSameKey(error)) coverKeys.release(key);
      const failure = coverFailure(error, texts);
      if (failure.kind !== "stale") {
        say(failure.message);
        return;
      }
      await onrefresh?.();
      if (left()) return;
      say(texts.coverConflict);
    }
  }

  /**
   * Says one message: in the viewer's status region while a viewer is open, as the page's region is
   * behind its modal dialog, and in the page's region when it is not.
   */
  function say(message: string): void {
    if (viewerOpen) notice = { message, serial: (noticeSerial += 1) };
    else onannounce(message);
  }

  /** As `say`, for what nothing on the page shows: the host's notice, unless a viewer is up. */
  function shout(message: string): void {
    if (viewerOpen) say(message);
    else ontoast(message);
  }

  /** The screen was left, or a viewer is on screen again: neither is for this screen to move focus in. */
  const notMine = (): boolean => controller.signal.aborted || viewerOpen;

  /**
   * The photos are out of the album: the grid and the selection drop them, the album is read again,
   * and the listing is read again behind it (which also supersedes any re-read still in flight, so
   * none of them comes back). A viewer that shows one moves to the nearest photo that stays, the next
   * else the one before, and closes only when there is none; a viewer on another photo stays where it
   * is. The grid's active photo moves to the nearest one that is not selected.
   */
  function drop(gone: ReadonlySet<string>): void {
    const nearest = (
      from: number,
      avoid?: ReadonlySet<string>,
    ): TimelineAsset | undefined => {
      const fits = (candidate: TimelineAsset): boolean =>
        !gone.has(candidate.id) && !avoid?.has(candidate.id);
      return (
        items.slice(from + 1).find(fits) ??
        items.slice(0, Math.max(0, from)).reverse().find(fits)
      );
    };
    const at = (wanted: string | null): number =>
      items.findIndex((candidate) => candidate.id === wanted);
    if (viewerOpen && viewerId !== null && gone.has(viewerId)) {
      const successor = nearest(at(viewerId));
      if (successor) viewerId = successor.id;
      else viewerOpen = false;
    }
    if (activeId !== null && gone.has(activeId)) {
      const from = at(activeId);
      activeId = (nearest(from, selection.ids) ?? nearest(from))?.id ?? null;
    }
    for (const asset of gone) taken.add(asset);
    items = items.filter((candidate) => !gone.has(candidate.id));
    selection = prune(selection, new Set(items.map((item) => item.id)));
    onremoved?.();
    void revalidate();
  }

  /** Focus that fell to the page goes to the grid, or to the title when the album is empty. */
  async function settleFocus(): Promise<void> {
    if (viewerOpen) return;
    await tick();
    if (notMine()) return;
    const held = document.activeElement;
    if (held !== null && held !== document.body) return;
    if (items.length > 0 && box?.isConnected) box.focus();
    else ontitle();
  }

  async function removed(assetId: string, message: string): Promise<void> {
    drop(new Set([assetId]));
    say(message);
    await settleFocus();
  }

  function choose(change: Change): void {
    if (change.refused) onannounce(windowTexts.selection.cap(SELECTION_CAP));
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
      if ((!held || held === document.body) && !notMine()) box?.focus();
    });
    if (was && announceExit) onannounce(windowTexts.selection.count(0));
  }

  /** One key per selection removed (album and sorted ids), kept while an answer may still be lost. */
  const bulkKeys = createRemoveKeyHolder();

  /**
   * Takes the selected photos out of the album in one request, at most 500 and one at a time. A
   * photo whose removal is already pending is left out of the request and said so; every photo the
   * request covers is pending meanwhile, so a viewer's Remove on it is busy and sends nothing. The
   * same selection tried again sends the same key and bytes; an answer the server stored ends the
   * key. The answer is the news: the photos it names (removed, or not found) leave the grid, and the
   * one message is made from it. A failure keeps the selection and says the problem's title.
   */
  async function removeSelected(): Promise<void> {
    if (bulkBusy || left()) return;
    const chosen = [...selection.ids];
    const covered = chosen.filter((asset) => !pending.has(asset));
    if (chosen.length === 0) return;
    if (covered.length === 0) {
      onannounce(texts.removing);
      return;
    }
    const key = bulkKeys.keyFor(id, covered);
    const own = items.every(
      (item) => !selection.ids.has(item.id) || isOwn(item),
    );
    bulkBusy = true;
    unfinished = null;
    for (const asset of covered) pending.add(asset);
    let message: string;
    let gone: Set<string> | null = null;
    let changed: boolean;
    const settled = onremovalsettled;
    const album = id;
    onremovalstart?.(album);
    try {
      const result = await removeFromAlbum(api, id, covered, key, signal);
      bulkKeys.release(key);
      gone = new Set([
        ...result.removed,
        ...result.skipped.map((skipped) => skipped.id),
      ]);
      message = removeSummary(
        result,
        chosen.length - covered.length,
        own,
        texts,
      );
      changed = result.removed.length > 0;
    } catch (error) {
      changed = retriesWithSameKey(error);
      if (!changed) bulkKeys.release(key);
      message = bulkRemoveFailure(error, texts);
    }
    for (const asset of covered) pending.delete(asset);
    bulkBusy = false;
    settled?.(album, changed);
    if (left()) return;
    if (gone) drop(gone);
    if (selecting && selection.ids.size === 0) leaveSelecting(false);
    else announcedCount = selection.ids.size;
    // Without select mode there is no bar to say a failure under.
    if (gone || !selecting) shout(message);
    else {
      unfinished = { of: selection, message };
      say(message);
    }
    await settleFocus();
  }

  /** The photos the picker was opened for. */
  let adding = $state(false);
  let addIds: readonly string[] = $state.raw([]);
  /** `addIds` is one photo from its menu: a selection beside it stays. */
  let addingOne = false;

  /** Why an action on the choice did not work, shown while the choice is still the one it left. */
  let unfinished: { readonly of: Selection; readonly message: string } | null =
    $state.raw(null);

  /** What could not be added stays picked. */
  function added(message: string, failed: readonly string[]): void {
    const kept = new Set(failed.filter((asset) => selection.ids.has(asset)));
    if (addingOne || kept.size === 0) {
      if (!addingOne) leaveSelecting(false);
      ontoast(message);
      return;
    }
    selection = { ids: kept, anchor: null, base: kept };
    announcedCount = kept.size;
    unfinished = { of: selection, message };
    say(message);
  }

  /** What can be done with the selection, or with `one` photo by its menu. */
  function actionsOn(
    assets: readonly TimelineAsset[],
    one?: string,
  ): ItemAction[] {
    const others = assets.some((asset) => !mayRemove(asset));
    const notMine = assets.some((asset) => !isOwn(asset));
    const why = `${menuId}-reason`;
    const list: ItemAction[] = [];
    if (canAdd)
      list.push({
        id: "add",
        label: windowTexts.selection.addToAlbum,
        keep: true,
        disabled: bulkBusy || notMine,
        describedby: notMine ? why : undefined,
        onselect: () => {
          addIds = one === undefined ? [...selection.ids] : [one];
          addingOne = one !== undefined;
          adding = true;
        },
      });
    list.push({
      id: "remove",
      label: windowTexts.viewer.removeFromAlbum,
      danger: true,
      loading: one === undefined && bulkBusy,
      disabled: others,
      describedby: others ? why : undefined,
      onselect: () => void (one === undefined ? removeSelected() : remove(one)),
    });
    return list;
  }
  const actions = $derived(actionsOn(chosen));

  /** Extends the selection to `asset`, over the photos that can be picked. */
  function extendTo(asset: TimelineAsset, anchor: string | null): Change {
    const ends = new Set([asset.id, anchor]);
    const change = extend(
      selection,
      items
        .filter((item) => wide || mayRemove(item) || ends.has(item.id))
        .map((item) => item.id),
      asset.id,
      anchor,
    );
    return {
      ...change,
      selection: prune(
        change.selection,
        new Set(pickable.map((item) => item.id)),
      ),
    };
  }

  /** The photo the member points at: select mode toggles it, a Shift press extends the range. */
  function pick(asset: TimelineAsset, shift: boolean): void {
    if (shift) choose(extendTo(asset, selection.anchor));
    else if (!wide && !mayRemove(asset)) onannounce(texts.onlyAdded);
    else choose(toggleInSelection(selection, asset.id));
  }

  /** Counts the re-reads started; only the latest one may replace what is shown. */
  let revalidation = 0;

  /**
   * Reads the photos that are shown again: after a write that may have taken a photo out, or quietly
   * for what others did, when nothing moves unless the photos did. Every page follows from the one
   * before it, so a photo that others added or took out leaves no gap. A timed look (`"start"`)
   * reads on only where the first page or the numbers of the whole album differ: far down a large
   * album all pages are too much to read every half minute.
   */
  async function revalidate(
    quiet: false | "start" | "all" = false,
  ): Promise<boolean> {
    const before = pages;
    const generation = ++revalidation;
    const mine = epoch;
    const old = (): boolean =>
      controller.signal.aborted ||
      pages !== before ||
      generation !== revalidation ||
      mine !== epoch;
    const had = new Set(items.map((asset) => asset.id));
    const end = items.at(-1)?.id;
    const fresh: TimelineAsset[] = [];
    const seen = new SvelteSet<string>();
    let last: string | null;
    let said: AlbumTotals | null;
    try {
      const first = await listFirstAssets(api, id, visit, controller.signal);
      if (old()) return true;
      said = first.totals;
      if (
        quiet === "start" &&
        said !== null &&
        JSON.stringify(said) === JSON.stringify(totals) &&
        first.items.every((asset, at) => asset.id === items[at]?.id)
      )
        return true;
      for (let page: Pick<typeof first, "items" | "nextCursor"> = first; ;) {
        for (const asset of page.items)
          if (!seen.has(asset.id)) {
            seen.add(asset.id);
            fresh.push(asset);
          }
        last = page.nextCursor;
        // As many as are shown, up to the last of them, or past where it was if it is gone.
        const past =
          (end !== undefined && seen.has(end)) ||
          !page.items.some((asset) => had.has(asset.id));
        if (last === null || (fresh.length >= had.size && past)) break;
        page = await listAlbumAssets(api, id, last, controller.signal);
        if (old()) return true;
      }
    } catch (error) {
      // What is shown stays; the next write or a retry reads again. A cursor that is refused is
      // never going to work again: the listing starts over.
      if (staleCursor(error) && !old()) void recover();
      return staleCursor(error);
    }
    const next = untaken(fresh);
    // Photos that changed places: the album may have been sorted anew, which makes another screen.
    const order = (
      list: readonly TimelineAsset[],
      other: ReadonlySet<string>,
    ): string =>
      list
        .filter((asset) => other.has(asset.id))
        .map((asset) => asset.id)
        .join();
    if (order(next, had) !== order(items, seen)) {
      recovering = true;
      const outcome = await onstale();
      recovering = false;
      if (outcome !== "same" || old()) return true;
    }
    nextCursor = last;
    // Before the quiet way out: a page not loaded may have changed.
    totals = said;
    if (quiet) {
      if (
        next.length === items.length &&
        next.every((asset, at) => asset.id === items[at]?.id)
      )
        return true;
      const arrived = next.some((asset) => !had.has(asset.id));
      // The album's cover and revision moved with its photos; what arrived is seen once read.
      void onrefresh?.().then(() => {
        if (arrived) onshown?.();
      });
    }
    items = next;
    revalidations += 1;
    return true;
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
      // The photo nearest below or above; past the first or last row, the end of the album.
      ArrowDown: neighbour(laid.boxes, active, 1) ?? items.length - 1,
      ArrowUp: neighbour(laid.boxes, active, -1) ?? 0,
      Home: 0,
      End: items.length - 1,
    };
    const index = target[event.key];
    if (index === undefined) return;
    event.preventDefault();
    void moveTo(index);
  }

  /** The photo whose menu is open, and where. In a selection the menu acts on all of it. */
  let menu: { asset: TimelineAsset; at: Point } | null = $state.raw(null);
  const menuId = $props.id();
  let favouriting = false;
  function askMenu(tile: Element, at: Point): boolean {
    const asset = items.find((candidate) => tileId(candidate) === tile.id);
    if (!asset) return false;
    if (selecting && selection.ids.has(asset.id) && selectionMenu.length === 0)
      return false;
    box?.focus();
    activeId = asset.id;
    menu = { asset, at };
    return true;
  }
  async function favouriteOne(asset: TimelineAsset): Promise<void> {
    if (favouriting) return;
    favouriting = true;
    const value = !asset.favourite;
    const done = await writeState(
      api,
      [asset.id],
      "favourite",
      value,
      controller.signal,
      windowTexts,
    );
    favouriting = false;
    if (left()) return;
    if ("failed" in done) {
      shout(done.failed);
      return;
    }
    say(
      bulkSummary("favourite", value, done.updated, done.missing, windowTexts),
    );
    await revalidate();
  }
  let downloadButton: DownloadControl | undefined = $state();
  const onSelection = $derived.by(
    () => menu !== null && selecting && selection.ids.has(menu.asset.id),
  );
  const selectionMenu = $derived([
    ...(canDownload && downloadButton?.ready()
      ? [
          {
            id: "download",
            label: windowTexts.download.label,
            onselect: downloadButton.start,
          },
        ]
      : []),
    ...menuOf(allowedOf(actions)),
  ]);
  const shareCtx = linkSharing();
  /** The photo whose menu asked for a link to it. */
  let linked: TimelineAsset | null = $state.raw(null);
  let linking = $state(false);
  const menuItems = $derived.by(() => {
    if (!menu) return [];
    const { asset } = menu;
    if (onSelection) return selectionMenu;
    const allowed = menuOf(allowedOf(actionsOn([asset], asset.id)));
    return [
      {
        id: "open",
        label: windowTexts.selection.open,
        hint: "Enter",
        onselect: () => {
          view(asset);
        },
      },
      ...(wide || mayRemove(asset)
        ? [
            {
              id: "select",
              label: windowTexts.selection.select,
              onselect: () => {
                selecting = true;
                pick(asset, false);
              },
            },
          ]
        : []),
      ...(canSetCover
        ? [
            {
              id: "cover",
              label: windowTexts.viewer.setCover,
              onselect: () => void setCover(asset.id),
            },
          ]
        : []),
      ...allowed.filter((action) => !action.danger),
      ...(isOwn(asset)
        ? [
            {
              id: "favourite",
              label:
                windowTexts.selection.actions[
                  asset.favourite ? "Unfavourite" : "Favourite"
                ],
              hint: "F",
              onselect: () => void favouriteOne(asset),
            },
            ...(shareCtx && asset.kind === "photo"
              ? [
                  {
                    id: "link",
                    label: windowTexts.viewer.shareLink,
                    onselect: () => {
                      linked = asset;
                      linking = true;
                    },
                  },
                ]
              : []),
            {
              id: "files",
              label: windowTexts.details.showInFiles,
              onselect: () =>
                void showInFiles(
                  api,
                  asset,
                  controller.signal,
                  openFile,
                  () => {
                    shout(windowTexts.details.filesFailed);
                  },
                ),
            },
          ]
        : []),
      ...allowed.filter((action) => action.danger),
    ];
  });

  function onKeydown(event: KeyboardEvent): void {
    if (
      asksToFavourite(event) &&
      !selecting &&
      activeAsset &&
      isOwn(activeAsset)
    ) {
      event.preventDefault();
      void favouriteOne(activeAsset);
    } else if (event.key === " " && selecting && activeAsset) {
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
        choose(extendTo(activeAsset, selection.anchor ?? before));
    }
  }

  // Esc leaves select mode wherever on this screen the focus is, unless the viewer is open: its Esc
  // is its own.
  function onPageKeydown(event: KeyboardEvent): void {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      !selecting ||
      viewerOpen
    )
      return;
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

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="photos"
  aria-busy={status === "loading" || undefined}
  onkeydown={onPageKeydown}
>
  {const selectable = $derived(status === "ready" && pickable.length > 0)}
  {#if selectable || beside}
    <div class="select">
      {#if beside}<span class="beside">{@render beside()}</span>{/if}
      {#if daysOffered}
        <LineHeights bind:body={line} />
        <RadioGroup
          variant="chips"
          legend={texts.arrange}
          options={[
            { value: "all", label: texts.all },
            { value: "days", label: texts.days },
          ]}
          value={byDay ? "days" : "all"}
          onchange={(choice: string) => {
            byDay = choice === "days";
            keepDays(account, byDay);
          }}
        />
      {/if}
      {#if selectable}
        <span>
          <Button
            aria-pressed={selecting}
            onclick={() => {
              if (selecting) leaveSelecting();
              else selecting = true;
            }}
          >
            {windowTexts.selection.select}
          </Button>
        </span>
      {/if}
    </div>
  {/if}
  {#if selecting && selection.ids.size > 0}
    <div class="chosen">
      <SelectionBar
        count={selection.ids.size}
        {actions}
        download={canDownload ? download : undefined}
        note={unfinished?.of === selection ? unfinished.message : undefined}
        onleave={() => {
          leaveSelecting();
        }}
      />
      {#if mayNeedReason}
        <p
          class="reason"
          id="{menuId}-reason"
          aria-live="polite"
          data-selection-reason
        >
          {reason}
        </p>
      {/if}
    </div>
  {/if}
  {#if status === "loading"}
    <div class="state"><Spinner label={texts.loading} /></div>
  {:else if status === "error" && problem}
    <div class="state"><ProblemView {problem} onretry={load} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState icon="photos" title={texts.none} description={empty} />
    </div>
  {:else}
    <div
      bind:this={box}
      class="grid"
      role="listbox"
      aria-label={texts.grid}
      aria-multiselectable={selecting ? "true" : undefined}
      aria-activedescendant={activeAsset ? tileId(activeAsset) : undefined}
      tabindex="0"
      style:height="{laid.height}px"
      onkeydown={onKeydown}
      {@attach itemMenu({ items: "[role=option]", ask: askMenu })}
      onclick={onClick}
    >
      {#if grouped}
        {#each laid.days as day (day.first)}
          <DayHeading
            date={day.date}
            locale={windowTexts.locale}
            year={years}
            top={day.top}
            height={day.height}
            line={heading}
          />
        {/each}
      {/if}
      {#each items as asset, index (asset.id)}
        {const place = $derived(laid.boxes[index])}
        {#if place}
          <PhotoTile
            {asset}
            {api}
            {locale}
            {failed}
            top={place.top}
            left={(place.left * 100) / (width || 960)}
            width={(place.width * 100) / (width || 960)}
            height={place.height}
            corners={corners(laid, index, "var(--radius-sm)")}
            active={index === active}
            position={nextCursor === null ? undefined : index + 1}
            of={nextCursor === null ? undefined : whole}
            picked={selecting && selection.ids.has(asset.id)}
            selecting={selecting && (wide || mayRemove(asset))}
            fresh={asset.new === true && !visit.neverOpened}
          />
        {/if}
      {/each}
    </div>
    {#if nextCursor !== null}
      <MorePhotos
        bind:area={moreArea}
        now={more}
        problem={moreProblem?.title ?? ""}
        after={nextCursor}
        onmore={showMore}
      />
    {/if}
  {/if}
  <Menu
    id="{menuId}-item"
    label={menuLabel(onSelection ? selection.ids.size : 0, windowTexts)}
    items={menuItems}
    at={menu?.at ?? null}
    ontoggle={(open: boolean) => {
      if (!open) menu = null;
    }}
  />
  {#if shareCtx && linked}
    <PhotoLink
      bind:open={linking}
      ctx={shareCtx}
      id={linked.id}
      motion={linked.has_motion === true}
    />
  {/if}
  {#if canAdd}
    <AddToAlbum bind:open={adding} {api} {signal} ids={addIds} ondone={added} />
  {/if}
  <Viewer
    bind:open={viewerOpen}
    bind:assetId={viewerId}
    {items}
    {api}
    {locale}
    view="album"
    refresh={revalidations}
    {openFile}
    canDownload={true}
    canChangeState={viewed !== undefined && isOwn(viewed)}
    canRemove={viewed !== undefined && mayRemove(viewed)}
    addedBy={viewed ? addedBy(viewed) : null}
    onremove={(asset: string) => void remove(asset)}
    removing={(asset: string) => pending.has(asset)}
    {canSetCover}
    onsetcover={(asset: string) => void setCover(asset)}
    {coverPending}
    {notice}
    onstate={async () => {
      await revalidate();
    }}
    {onannounce}
    {signal}
    onclose={viewerClosed}
  />
</div>

{#snippet download(compact: boolean)}
  <Download
    bind:this={downloadButton}
    {compact}
    {api}
    {signal}
    target={{
      assets: chosen.map((asset) => asset.id),
      file: chosen.length === 1 ? chosen[0] : undefined,
    }}
    {locale}
  />
{/snippet}

<style>
  .select {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: flex-end;
  }
  .beside {
    margin-inline-end: auto;
  }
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
  /* What Download says hangs below this, over the photos. */
  .chosen {
    position: relative;
    container-type: inline-size;
  }
  .reason {
    margin: 0;
    min-height: 1lh;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  /* The narrowest screens need two lines for the longest reason. */
  @container (max-width: 20rem) {
    .reason {
      min-height: 2lh;
    }
  }
</style>
