<script lang="ts">
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import type { ApiAccess, ModuleContext } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    focusedElement,
    Icon,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import {
    albumPath,
    ALBUMS_PATH,
    listAlbums,
    listEvery,
    LIST_PAGE,
    listShared,
    newLabel,
    readProblem,
    stamp,
    type AlbumDetail,
    type AlbumRoute,
    type AlbumSummary,
  } from "./albums.ts";
  import { ownCaption } from "./album-text.ts";
  import { albumsTexts } from "./texts/albums-en.ts";
  import { photosTexts, translated } from "./texts/index.ts";
  import type { AlbumStep, AskAlbum } from "./album-actions.ts";
  import NewCount from "./NewCount.svelte";
  import AlbumGrid from "./AlbumGrid.svelte";
  import { offersDownload } from "./save-original.ts";
  import Lazy from "./Lazy.svelte";
  import NewAlbum from "./NewAlbum.svelte";
  import SharedAlbums from "./SharedAlbums.svelte";
  import {
    formerNames,
    listLeftBehind,
    type LeftBehindAlbum,
  } from "./left-behind.ts";

  let {
    ctx,
    api,
    signal,
    route,
    onnavigate,
    openFile,
    onannounce,
    onchange,
    onmenu,
    step = null,
    onstepped,
    phones,
    tabs,
    phonesFirst = false,
    sidebar = false,
  }: {
    /** The window's context, for what the shared components need of it. */
    ctx: ModuleContext;
    api: ApiAccess;
    signal: AbortSignal;
    /** What the route asks of the section: the list, one album, or an album that is not there. */
    route: AlbumRoute;
    /** Moves to a path of this module. */
    onnavigate: (path: string) => void;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    /** Says something through the page's status region. */
    onannounce: (message: string) => void;
    /** Something that the lists show may have changed. */
    onchange?: () => void;
    onmenu?: AskAlbum;
    /** What the open album does as soon as it is there. */
    step?: AlbumStep | null;
    onstepped?: () => void;
    /** The way to the phone backups, where the window has no sidebar to hold it. */
    phones?: Snippet | undefined;
    /** On a phone, the two tabs that stand where the title would. */
    tabs?: Snippet | undefined;
    /** Puts `phones` above the covers instead of after them. */
    phonesFirst?: boolean;
    /** The window has a sidebar, which leads to every album. */
    sidebar?: boolean;
  } = $props();

  const windowTexts = photosTexts();
  const texts = albumsTexts();
  let section: HTMLElement | undefined = $state();
  let switcher: HTMLElement | undefined = $state();
  let creating = $state(false);
  let detailPart = $state.raw<typeof import("./AlbumDetail.svelte")>();
  /** Which list the list screen shows; it stays while an album is open, so Back returns to it. */
  let listing: "mine" | "shared" | "left" | "links" = $state("mine");
  /** The member picked a list; where they start is then no longer decided for them. */
  let chosen = false;

  /**
   * Whether a member without an album of their own has one shared with them, which is what they
   * came for. A failure says nothing, and they stay.
   */
  async function onlyShared(): Promise<boolean> {
    await sharedReading;
    // Not once they picked a list while this was read.
    return (shared.items?.length ?? 0) > 0 && !chosen;
  }

  /** Shared albums of people who left; only a household owner asks, and only they can end them. */
  const householdOwner = untrack(
    () => ctx.session.kind === "user" && ctx.session.role === "owner",
  );
  let leftBehind: readonly LeftBehindAlbum[] = $state([]);
  let formers: ReadonlyMap<string, string> = $state(new Map());
  let leftEntry: HTMLElement | undefined = $state();

  let items: readonly AlbumSummary[] = $state([]);
  let nextCursor: string | null = $state(null);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);
  let heading: HTMLElement | undefined = $state();
  let moreArea: HTMLElement | undefined = $state();

  /** When the member saw an album in this window, on the clock of `stamp`. */
  const seenAt = new SvelteMap<string, number>();
  /**
   * The albums shared with the member, as of the read sent at `sentAt`: the tiles and the switch's
   * number both come from it, so they cannot disagree.
   */
  let shared: { items: readonly AlbumSummary[] | null; sentAt: number } =
    $state.raw({
      items: null,
      sentAt: 0,
    });
  let sharedProblem: ProblemError | null = $state(null);
  let sharedReading: Promise<unknown> = Promise.resolve();
  /** Every album of the member, for the switch's number: the list on screen holds only some. */
  let mine: { items: readonly AlbumSummary[]; sentAt: number } = $state.raw({
    items: [],
    sentAt: 0,
  });
  /** An album of their own, against the read that listed it last. */
  const ownMarker = (album: AlbumSummary, readAt: number): string | null =>
    (seenAt.get(album.id) ?? 0) > readAt ? null : newLabel(album, windowTexts);
  const newMineCount = $derived.by(() => {
    const marks = new SvelteMap(
      mine.items.map((album) => [album.id, ownMarker(album, mine.sentAt)]),
    );
    for (const album of items) {
      const readAt = seen[album.id]?.readAt ?? 0;
      if (!marks.has(album.id) || readAt >= mine.sentAt)
        marks.set(album.id, ownMarker(album, readAt));
    }
    return [...marks.values()].filter((mark) => mark !== null).length;
  });
  /** A failure keeps the last number: the list itself says what is wrong. */
  async function readMine(): Promise<boolean> {
    const sentAt = stamp();
    try {
      const found = await listEvery(
        api,
        controller.signal,
        "owned",
        LIST_PAGE,
        texts.loadFailed,
      );
      if (sentAt > mine.sentAt) mine = { items: found, sentAt };
      return true;
    } catch {
      return controller.signal.aborted;
    }
  }

  const sharedMarker = (album: AlbumSummary): string | null =>
    (seenAt.get(album.id) ?? 0) > shared.sentAt
      ? null
      : newLabel(album, windowTexts);
  const newSharedCount = $derived(
    shared.items?.filter((album) => sharedMarker(album) !== null).length ?? 0,
  );

  /** Reads what the list on screen shows again, for what others did meanwhile. */
  async function check(): Promise<boolean> {
    if (route.kind !== "list" || listing === "left") return true;
    const [own, all, others] = await Promise.all([
      listing === "mine" ? refreshOwn() : true,
      readMine(),
      readShared(),
    ]);
    return own && all && others;
  }

  /**
   * Reads the pages the member has loaded again. Left alone while anything else is at work on the
   * list, and dropped when something was meanwhile. It brings the counts too, also those that
   * could not be read before.
   */
  async function refreshOwn(): Promise<boolean> {
    const settled = () =>
      status === "ready" && more !== "loading" && pending.size === 0;
    if (!settled()) return true;
    const before = items;
    const sentAt = stamp();
    const found = new SvelteMap<string, AlbumSummary>();
    let cursor: string | null = null;
    let pages = 0;
    try {
      do {
        const page = await listAlbums(
          api,
          cursor,
          controller.signal,
          "owned",
          undefined,
          texts.loadFailed,
        );
        for (const item of page.items) found.set(item.id, item);
        cursor = page.nextCursor;
        pages += 1;
      } while (cursor !== null && pages < pagesLoaded);
    } catch {
      return false;
    }
    if (controller.signal.aborted || items !== before || !settled())
      return true;
    const fresh = [...found.values()];
    read(fresh);
    items = fresh;
    nextCursor = cursor;
    pagesLoaded = Math.max(1, pages);
    for (const item of fresh) {
      if (sentAt <= (dirty.get(item.id) ?? sentAt)) continue;
      dirty.delete(item.id);
      unavailable.delete(item.id);
    }
    // An album this read listed first may have changed while it was out.
    distrust(fresh, sentAt);
    return true;
  }

  /** A failure keeps what is there; with nothing there, the list says so. */
  async function readShared(): Promise<boolean> {
    const sentAt = stamp();
    try {
      const items = await listShared(api, controller.signal, texts.loadFailed);
      if (sentAt > shared.sentAt) shared = { items, sentAt };
      sharedProblem = null;
      return true;
    } catch (error) {
      if (controller.signal.aborted) return true;
      if (shared.items === null)
        sharedProblem ??= readProblem(error, texts.loadFailed);
      return false;
    }
  }

  const refreshShared = (): void => {
    sharedReading = readShared();
  };

  const controller = new AbortController();
  const stop = () => {
    controller.abort();
  };
  /** The list is read when it is first on screen; an album opened directly leaves it for later. */
  let listStarted = false;
  onMount(() => {
    signal.addEventListener("abort", stop);
    const stopFresh = keepFresh(check, LIST_MS);
    return () => {
      stopFresh();
      signal.removeEventListener("abort", stop);
      stop();
    };
  });

  /** Nobody asked for them, so a failure only leaves their entry out. */
  async function loadLeftBehind(): Promise<void> {
    try {
      const found = await listLeftBehind(api, controller.signal);
      if (found.length > 0) formers = await formerNames(api, controller.signal);
      leftBehind = found;
    } catch {
      leftBehind = [];
    }
  }

  async function backFromLeftBehind(): Promise<void> {
    listing = "mine";
    await tick();
    (
      leftEntry?.querySelector<HTMLElement>("button") ??
      section?.querySelector<HTMLElement>("[data-albums-heading]")
    )?.focus();
  }

  // The switch scrolls on a narrow window: the chosen list stays in view, also when a count widens it.
  // The row is scrolled by hand, since scrollIntoView would also move where the next Tab starts.
  $effect(() => {
    // Reading the counts runs this again when a badge widens the row. The left-behind list has no switch.
    if (newMineCount + newSharedCount < 0 || listing === "left") return;
    const chosenList = switcher?.querySelector('[aria-pressed="true"]');
    if (!switcher || !chosenList) return;
    const box = chosenList.getBoundingClientRect();
    const row = switcher.getBoundingClientRect();
    switcher.scrollLeft +=
      Math.max(0, box.right - row.right) + Math.min(0, box.left - row.left);
  });
  $effect(() => {
    if (route.kind !== "list") {
      returnTo = route.kind === "detail" ? route.id : "";
      return;
    }
    untrack(refreshShared);
    void untrack(readMine);
    if (!listStarted) {
      listStarted = true;
      if (householdOwner) void loadLeftBehind();
      untrack(() => {
        void load();
      });
    } else {
      if (returnTo !== null) void returnFocus();
      untrack(() => {
        if (dirty.size > 0) void refreshCounts();
      });
    }
  });

  /**
   * The album the member came back from, or "" for one that is not there; the list puts focus on
   * its tile, or on the heading when that tile is not on the list.
   */
  let returnTo: string | null = null;

  async function returnFocus(): Promise<void> {
    if (returnTo === null || status === "loading") return;
    const album = returnTo;
    // After a failure the heading takes the focus, and the album still waits for "Try again".
    if (status !== "error") returnTo = null;
    await tick();
    if (controller.signal.aborted || route.kind !== "list") return;
    // A list that was read late must not pull focus from where the member has gone meanwhile.
    const held = document.activeElement;
    // The two tabs stand on the title line, and count as gone elsewhere too.
    const inside = section?.contains(held) === true && !held?.closest("nav");
    if (held !== null && held !== document.body && !inside) return;
    (
      (album
        ? section?.querySelector<HTMLElement>(`[data-album-id="${album}"]`)
        : null) ?? section?.querySelector<HTMLElement>("[data-albums-heading]")
    )?.focus();
  }

  /** "Try again" goes with the problem, so the list takes the focus as if the member came back to it. */
  function retry(): void {
    returnTo ??= "";
    void load();
  }

  /** A failure without a problem type of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown): ProblemError => {
    if (error instanceof ProblemError && error.type !== "about:blank")
      return error;
    const failure = error instanceof ProblemError ? error : null;
    return new ProblemError(
      {
        type: "urn:stube:problem:internal",
        title: failure?.title ?? texts.loadFailed,
        status: failure?.status ?? 500,
        detail: failure?.detail,
      },
      new Response(null, { status: failure?.status ?? 500 }),
    );
  };

  async function load(): Promise<void> {
    status = "loading";
    problem = null;
    try {
      const sentAt = stamp();
      const page = await listAlbums(
        api,
        null,
        controller.signal,
        "owned",
        undefined,
        texts.loadFailed,
      );
      read(page.items);
      items = page.items;
      nextCursor = page.nextCursor;
      pagesLoaded = 1;
      if (page.items.length === 0 && !chosen && (await onlyShared()))
        listing = "shared";
      status = "ready";
      distrust(page.items, sentAt);
    } catch (error) {
      if (controller.signal.aborted) return;
      problem = asProblem(error);
      status = "error";
    }
    void returnFocus();
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    more = "loading";
    moreProblem = null;
    try {
      const sentAt = stamp();
      const page = await listAlbums(
        api,
        nextCursor,
        controller.signal,
        "owned",
        undefined,
        texts.loadFailed,
      );
      const holdsFocus = moreArea?.contains(focusedElement()) ?? false;
      // A page can repeat an album that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      const added = page.items.filter((item) => !shown.has(item.id));
      read(added);
      items = [...items, ...added];
      nextCursor = page.nextCursor;
      pagesLoaded += 1;
      distrust(added, sentAt);
      more = "idle";
      if (holdsFocus && page.nextCursor === null) {
        await tick();
        heading?.focus();
        onannounce(texts.allShown);
      }
    } catch (error) {
      if (controller.signal.aborted) return;
      moreProblem = asProblem(error);
      more = "error";
      onannounce(texts.moreFailed);
    }
  }

  /**
   * What the list knows of how new each of its entries is. A list read carries no revision, so an
   * entry starts with none and the point at which that read answered; an album answer then moves it
   * on to its revision.
   */
  const seen: Record<
    string,
    { revision: number | null; readAt: number } | undefined
  > = {};

  /** A read of the list answered: what it shows is the albums as they were before that moment. */
  function read(listed: readonly AlbumSummary[]): void {
    const readAt = stamp();
    for (const item of listed) seen[item.id] = { revision: null, readAt };
  }

  /**
   * An edit moves the album to the top of the list under its new words, as the server orders it by
   * its last change. An album the list does not hold is left out: it is read with the list.
   *
   * An answer applies only if it is newer than what the list shows. Against an entry that came from
   * an album answer, that is a higher revision. Against one that came from a list read, which has
   * no revision, it is a request sent after that read answered: it was settled after the read's
   * snapshot. Time stamps play no part: `now()` is the start of a transaction, which can be earlier
   * for the edit that committed later. `sentAt` is when the request that brought `album` was sent.
   */
  function edited(album: AlbumDetail, sentAt: number): void {
    const held = items.find((item) => item.id === album.id);
    const entry = seen[album.id];
    if (!held || !entry) return;
    const newer =
      entry.revision === null
        ? sentAt > entry.readAt
        : album.revision > entry.revision;
    if (!newer) return;
    entry.revision = album.revision;
    entry.readAt = stamp();
    items = [
      {
        ...held,
        title: album.title,
        description: album.description,
        cover: album.cover ?? null,
        updated_at: album.updated_at,
      },
      ...items.filter((item) => item.id !== album.id),
    ];
  }

  /**
   * The albums whose count is not known to be current, by the stamp at which the removal that
   * moved it settled. The count is the owner's listing count, which the server alone knows (hidden
   * photos and paired clips are withheld), so it is never worked out from what was removed: it is
   * not shown until a read of the list sent after the removal has brought it.
   */
  const dirty = new SvelteMap<string, number>();
  /** Dirty albums whose count could not be read; they are tried again on the next return. */
  const unavailable = new SvelteSet<string>();
  /** The pages of the list the member has loaded; a read for counts goes one page further. */
  let pagesLoaded = 0;
  /** The removals sent and not yet settled, by album: a count is not known while one is out. */
  const pending = new SvelteMap<string, number>();
  let refreshing = false;
  let again = false;
  /** When a removal that took photos out last settled, by album, held or not. */
  const changedAt: Record<string, number> = {};

  /** A removal from `albumId` was sent: its count is not known until it settles and is read. */
  function removalStart(albumId: string): void {
    if (controller.signal.aborted) return;
    pending.set(albumId, (pending.get(albumId) ?? 0) + 1);
  }

  /**
   * A removal from `albumId` settled, by an answer or a failure. When it may have taken photos out
   * (it said so, or nothing says it did not), the album's count is dirty until a read sent after
   * this moment has brought it, and a list that is on screen reads it at once and silently.
   */
  function removalSettled(albumId: string, changed: boolean): void {
    // The section was left: the next time it is shown, the list is read afresh.
    if (controller.signal.aborted) return;
    const outstanding = (pending.get(albumId) ?? 1) - 1;
    if (outstanding > 0) pending.set(albumId, outstanding);
    else pending.delete(albumId);
    if (changed) outdated(albumId);
    // The last removal out for an album that is still unknown ends the wait, whatever it did: it
    // may have been the one that kept an earlier change from being read.
    if (dirty.has(albumId) && route.kind === "list") void refreshCounts();
  }

  /**
   * What the list shows of `albumId` is no longer current. Noted whether or not the list holds the
   * album yet: a page that was sent before this is stale.
   */
  function outdated(albumId: string): void {
    if (controller.signal.aborted) return;
    changedAt[albumId] = stamp();
    if (items.some((item) => item.id === albumId)) {
      dirty.set(albumId, changedAt[albumId] ?? stamp());
      unavailable.delete(albumId);
    }
  }

  /**
   * A share of `albumId` changed, or photos were added to it; the answer can arrive after the member
   * is back on the list.
   */
  function albumChanged(albumId: string): void {
    outdated(albumId);
    if (dirty.has(albumId) && route.kind === "list") void refreshCounts();
  }

  /**
   * Page reads answer after they were sent. An album on one whose removal settled after it was sent
   * (or is still out) comes with the count it had before: it is dirty, not shown, and read again.
   */
  function distrust(listed: readonly AlbumSummary[], sentAt: number): void {
    for (const item of listed) {
      const settledAt = changedAt[item.id] ?? 0;
      if (!pending.has(item.id) && settledAt <= sentAt) continue;
      dirty.set(item.id, stamp());
      unavailable.delete(item.id);
    }
    if (dirty.size > 0 && route.kind === "list") void refreshCounts();
  }

  /**
   * Reads the list from its first page to look up the dirty albums, and puts each one's count in
   * place: no album moves, none is added, the cursor and the other entries are left alone. A removal
   * only moves an album up the list, so the pages the member has loaded plus one are enough unless
   * more changes than that landed meanwhile; then the count stays unavailable, and is tried again
   * on the next return. The words of an entry change only under the newer-only rule.
   */
  async function refreshCounts(): Promise<void> {
    if (refreshing) {
      again = true;
      return;
    }
    const held = new SvelteSet(items.map((item) => item.id));
    for (const id of [...dirty.keys()]) if (!held.has(id)) dirty.delete(id);
    if (dirty.size === 0) return;
    refreshing = true;
    const sentAt = stamp();
    const targets = new Map(dirty);
    const missing = new SvelteSet(targets.keys());
    for (const id of missing) unavailable.delete(id);
    try {
      let cursor: string | null = null;
      for (
        let pages = 0;
        pages < pagesLoaded + 1 && missing.size > 0;
        pages += 1
      ) {
        const answer = await listAlbums(
          api,
          cursor,
          controller.signal,
          "owned",
          undefined,
          texts.loadFailed,
        );
        if (controller.signal.aborted) return;
        for (const fresh of answer.items) {
          const settledAt = targets.get(fresh.id);
          if (settledAt === undefined || !missing.delete(fresh.id)) continue;
          // A read sent before the removal settled says nothing about it.
          if (
            sentAt <= settledAt ||
            dirty.get(fresh.id) !== settledAt ||
            pending.has(fresh.id)
          )
            continue;
          countRead(fresh, sentAt);
          dirty.delete(fresh.id);
        }
        if (answer.nextCursor === null) break;
        cursor = answer.nextCursor;
      }
    } catch {
      if (controller.signal.aborted) return;
    } finally {
      refreshing = false;
    }
    for (const id of missing) if (dirty.has(id)) unavailable.add(id);
    // A removal that settled while this read was out, or that this read was sent before, is read
    // again once: the one refresh in flight and at most one behind it.
    const behind =
      again || [...dirty.values()].some((settledAt) => settledAt > sentAt);
    again = false;
    if (behind && route.kind === "list" && !controller.signal.aborted)
      void refreshCounts();
  }

  /**
   * The fresh entry's count goes in place, and whether it is shared: both come from list reads alone,
   * and `refreshCounts` lets no read through that was sent before the last change to them settled.
   * Its words go in place too, when the read is newer than the entry.
   */
  function countRead(fresh: AlbumSummary, sentAt: number): void {
    const entry = seen[fresh.id];
    const newer = entry !== undefined && sentAt > entry.readAt;
    items = items.map((held) =>
      held.id !== fresh.id
        ? held
        : newer
          ? fresh
          : { ...held, count: fresh.count, shared: fresh.shared },
    );
    if (newer) seen[fresh.id] = { revision: null, readAt: stamp() };
  }

  /** The album a create made while the list was in error; the list is read again for it. */
  let recovering: AlbumSummary | null = null;

  /**
   * A new album goes to the top of the list as it is, with no read of the list. From the error
   * state there is no list to put it in, so the list is read again instead.
   */
  function inserted(album: AlbumSummary): void {
    if (status === "error") {
      recovering = album;
      void recover(album);
      return;
    }
    read([album]);
    items = [album, ...items.filter((item) => item.id !== album.id)];
    onannounce(texts.created);
  }

  /**
   * Reads the list again after a create from the error state. The album exists either way: if the
   * read works, its tile takes focus; if not, the problem stays, and the heading takes it.
   */
  async function recover(album: AlbumSummary): Promise<void> {
    returnTo = null;
    await load();
    if (recovering?.id === album.id) recovering = null;
    if (controller.signal.aborted) return;
    onannounce(texts.created);
    await focusAlbum(album, true);
  }

  async function focusAlbum(
    album: AlbumSummary,
    recovered = false,
  ): Promise<void> {
    // The dialog closing is not the end of a create that is still reading the list again.
    if (!recovered && recovering?.id === album.id) return;
    await tick();
    // With no tile to take it, the heading does; the button that opened the dialog may be gone.
    (
      section?.querySelector<HTMLElement>(`[data-album-id="${album.id}"]`) ??
      section?.querySelector<HTMLElement>("[data-albums-heading]")
    )?.focus();
  }
</script>

{#snippet newAlbum()}
  <Button
    variant="primary"
    title={texts.newAlbum}
    onclick={() => {
      creating = true;
    }}
  >
    <span class="plus"><Icon name="plus" /></span>
    <span class="word">{texts.newAlbum}</span>
  </Button>
{/snippet}

{#if route.kind !== "list"}
  <!-- Its own download: the timeline and the list have no use for it. -->
  <Lazy
    load={async () => (detailPart = await import("./AlbumDetail.svelte"))}
    loaded={detailPart}
    onback={() => {
      onnavigate(ALBUMS_PATH);
    }}
  >
    {#snippet children({ default: AlbumDetailScreen })}
      <AlbumDetailScreen
        {ctx}
        {api}
        signal={controller.signal}
        id={route.kind === "detail" ? route.id : null}
        {sidebar}
        onback={() => {
          onnavigate(ALBUMS_PATH);
        }}
        {openFile}
        {onannounce}
        {step}
        {onstepped}
        onedited={(album: AlbumDetail, sentAt: number) => {
          edited(album, sentAt);
          onchange?.();
        }}
        onremovalstart={removalStart}
        onremovalsettled={(id: string, changed: boolean) => {
          removalSettled(id, changed);
          onchange?.();
        }}
        onsharechange={(id: string) => {
          albumChanged(id);
          onchange?.();
        }}
        onadded={(id: string) => {
          albumChanged(id);
          onchange?.();
        }}
        onseen={(id: string) => {
          seenAt.set(id, stamp());
          onchange?.();
        }}
      />
    {/snippet}
  </Lazy>
{:else}
  <section
    bind:this={section}
    class="albums"
    aria-label={texts.title}
    aria-busy={status === "loading" || undefined}
  >
    {#if listing === "left"}
      <Lazy
        load={() => import("./LeftBehindAlbums.svelte")}
        onback={backFromLeftBehind}
      >
        {#snippet children({ default: LeftBehindAlbums })}
          <LeftBehindAlbums
            {api}
            signal={controller.signal}
            albums={leftBehind}
            names={formers}
            onback={backFromLeftBehind}
            ondeleted={(id: string) => {
              leftBehind = leftBehind.filter((album) => album.id !== id);
            }}
            {onannounce}
          />
        {/snippet}
      </Lazy>
    {:else}
      <div class={["head", { tabbed: tabs, long: translated() }]}>
        {@render tabs?.()}
        <h1
          class={["heading", { unseen: tabs }]}
          tabindex="-1"
          data-albums-heading
          bind:this={heading}
        >
          {texts.title}
        </h1>
        <div class="actions">
          {#if offersDownload(ctx)}
            <Lazy load={() => import("./AlbumReview.svelte")}>
              {#snippet children({ default: AlbumReview })}
                <AlbumReview {ctx} signal={controller.signal} {onnavigate} />
              {/snippet}
            </Lazy>
          {/if}
          {#if listing === "mine" && ((status === "ready" && items.length > 0) || status === "error")}{@render newAlbum()}{/if}
        </div>
      </div>
      <div
        class="switch"
        role="group"
        aria-label={texts.switch}
        bind:this={switcher}
      >
        <Button
          variant={listing === "mine" ? "secondary" : "quiet"}
          aria-pressed={listing === "mine"}
          onclick={() => {
            chosen = true;
            listing = "mine";
            void readMine();
            void refreshOwn();
          }}
        >
          {texts.mine}<NewCount count={newMineCount} />
        </Button>
        <Button
          variant={listing === "shared" ? "secondary" : "quiet"}
          aria-pressed={listing === "shared"}
          onclick={() => {
            chosen = true;
            listing = "shared";
            refreshShared();
          }}
        >
          {texts.sharedWithMe}<NewCount count={newSharedCount} />
        </Button>
        <Button
          variant={listing === "links" ? "secondary" : "quiet"}
          aria-pressed={listing === "links"}
          onclick={() => {
            chosen = true;
            listing = "links";
          }}
        >
          {texts.links}
        </Button>
      </div>
      {#if phones && phonesFirst && listing !== "links"}<div class="phones">
          {@render phones()}
        </div>{/if}

      {#if listing === "links"}
        <Lazy load={() => import("./SharedLinks.svelte")}>
          {#snippet children({ default: SharedLinks })}
            <SharedLinks {ctx} signal={controller.signal} />
          {/snippet}
        </Lazy>
      {:else if listing === "shared"}
        <SharedAlbums
          {api}
          signal={controller.signal}
          items={shared.items}
          problem={sharedProblem}
          onretry={() => {
            sharedProblem = null;
            refreshShared();
          }}
          marker={sharedMarker}
          {onmenu}
          onopen={(id: string) => {
            onnavigate(albumPath(id));
          }}
        />
      {:else if status === "loading"}
        <div class="state"><Spinner label={texts.loading} /></div>
      {:else if status === "error" && problem}
        <div class="state"><ProblemView {problem} onretry={retry} /></div>
      {:else if items.length === 0}
        <div class="state">
          <EmptyState
            icon="photos"
            title={texts.none}
            description={texts.noneMeaning}
            actions={newAlbum}
          />
        </div>
      {:else}
        <AlbumGrid
          {api}
          {items}
          {onmenu}
          onopen={(id: string) => {
            onnavigate(albumPath(id));
          }}
          caption={(album: AlbumSummary) =>
            unavailable.has(album.id) && !pending.has(album.id)
              ? texts.countUnavailable
              : dirty.has(album.id) || pending.has(album.id)
                ? texts.countUpdating
                : ownCaption(album, texts)}
          marker={(album: AlbumSummary) =>
            ownMarker(album, seen[album.id]?.readAt ?? 0)}
        />
        {#if more === "error" && moreProblem}
          <p class="more-problem">{moreProblem.title}</p>
        {/if}
        {#if nextCursor !== null}
          <div class="more" bind:this={moreArea}>
            <Button loading={more === "loading"} onclick={showMore}>
              {texts.more}
            </Button>
          </div>
        {/if}
      {/if}
      {#if listing === "mine" && status === "ready" && leftBehind.length > 0}
        <div class="more" bind:this={leftEntry}>
          <Button
            variant="quiet"
            onclick={() => {
              listing = "left";
            }}
          >
            {texts.leftBehind.entry(leftBehind.length)}
          </Button>
        </div>
      {/if}
      {#if phones && !phonesFirst && listing !== "links"}<div class="phones">
          {@render phones()}
        </div>{/if}
    {/if}
  </section>
{/if}

<NewAlbum
  bind:open={creating}
  {api}
  signal={controller.signal}
  oncreated={(album: AlbumSummary) => {
    inserted(album);
    onchange?.();
  }}
  onfocus={focusAlbum}
  onfailed={onannounce}
/>

<style>
  .albums {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
    min-height: 0;
    padding: var(--space-4) var(--space-6);
    overflow-y: auto;
  }
  .head {
    container: head / inline-size;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }
  /* Tabs and actions share one line on a phone. They reach into the margin, so that the tabs are
     where the other screens have them. */
  .head.tabbed {
    gap: var(--space-2);
    margin-inline: calc(-1 * var(--space-3));
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-inline-start: auto;
    white-space: nowrap;
  }
  .plus {
    display: none;
  }
  /* The title line of a phone: the icon stands for the words, which stay the name. */
  @container head (max-width: 424px) {
    .tabbed .plus {
      display: grid;
    }
    .tabbed .word {
      position: absolute;
      inline-size: 1px;
      block-size: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  /* The tabs move closer together, so that the actions stay beside them. */
  @container head (max-width: 366px) {
    .tabbed > :global([data-photos-sections] button) {
      padding-inline: var(--space-1);
    }
  }
  /* A translation's words are longer: they give way on any phone. */
  @container head (max-width: 31rem) {
    .long.tabbed .plus {
      display: grid;
    }
    .long.tabbed .word {
      position: absolute;
      inline-size: 1px;
      block-size: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
  /* Flush with the album titles. */
  .phones :global(.line) {
    padding-inline: 0;
  }
  /* One row, which scrolls sideways where a phone cannot hold it; the padding leaves room for the
     focus ring. On a phone the buttons give up padding to fit. */
  .switch {
    display: flex;
    flex: none;
    gap: var(--space-2);
    overflow-x: auto;
    margin: calc(-1 * var(--space-1));
    padding: var(--space-1);
  }
  .switch :global(button) {
    flex: none;
    white-space: nowrap;
  }
  @media (max-width: 480px) {
    .switch :global(button) {
      padding-inline: var(--space-2);
    }
  }
  .heading {
    margin: 0;
    outline: none;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .heading.unseen {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .state {
    display: grid;
    place-items: center;
    flex: 1;
  }
  .more-problem {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .more {
    display: flex;
    justify-content: center;
  }
</style>
