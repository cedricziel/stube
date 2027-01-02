<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess, ModuleContext } from "@stube/sdk";
  import {
    Button,
    IconButton,
    MenuButton,
    ProblemView,
    Spinner,
    type MenuItem,
  } from "@stube/ui";
  import Download from "./Download.svelte";
  import { offersDownload } from "./save-original.ts";
  import Lazy from "./Lazy.svelte";
  import AlbumPeople from "./AlbumPeople.svelte";
  import AlbumCover from "./AlbumCover.svelte";
  import AlbumPhotos from "./AlbumPhotos.svelte";
  import { albumActions, type AlbumStep } from "./album-actions.ts";
  import { photosTexts } from "./texts/index.ts";
  import { features } from "./features.ts";
  import LeaveAlbum from "./LeaveAlbum.svelte";
  import { uploading } from "./upload-context.ts";
  import { uploads } from "./uploads.ts";
  import { callerId, memberNames } from "./members.ts";
  import type { TimelineAsset } from "./timeline.ts";
  import ShareAlbum from "./ShareAlbum.svelte";
  import {
    getAlbum,
    markSeen,
    mayContribute,
    offersAdding,
    stamp,
    newVisit,
    type AlbumDetail as AlbumDetailData,
    type AlbumTotals,
    canUseAlbums,
  } from "./albums.ts";
  import { contentsLine, totalsLine, withNews } from "./album-page-text.ts";
  import { albumPageTexts } from "./texts/album-en.ts";

  /**
   * One album: a way back, its title and description. `id` is `null` for a route that names no
   * album, which is as unavailable as an album that is gone or that the member may not see; the two
   * are worded alike, so the screen never tells more than an answer does.
   */
  const windowTexts = photosTexts();
  const labels = windowTexts.albumActions;
  const texts = albumPageTexts();
  let {
    ctx,
    api,
    signal,
    id,
    sidebar = false,
    onback,
    openFile,
    onannounce,
    onedited,
    onremovalstart,
    onremovalsettled,
    onsharechange,
    onadded,
    onseen,
    step = null,
    onstepped,
  }: {
    ctx: ModuleContext;
    api: ApiAccess;
    signal: AbortSignal;
    id: string | null;
    /** The sidebar leads back to the albums, so the page does not. */
    sidebar?: boolean;
    onback: () => void;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    /** Says something through the page's status region. */
    onannounce: (message: string) => void;
    /**
     * The album's words changed, by an edit or on being read again: whatever became of the dialog.
     * `sentAt` is when the request that brought them was sent, on the clock of `stamp`.
     */
    onedited: (album: AlbumDetailData, sentAt: number) => void;
    /** A removal from the album was sent; `onremovalsettled` follows, also after the screen was left. */
    onremovalstart?: (albumId: string) => void;
    /** A removal from the album settled; `changed` when it may have taken photos out. */
    onremovalsettled?: (albumId: string, changed: boolean) => void;
    /** The album was shared, or a share of it removed: the list's entry is out of date. */
    onsharechange?: (albumId: string) => void;
    /** Photos were added to the album, also after the screen was left: its entry is out of date. */
    onadded?: (albumId: string) => void;
    /** The server took note that the member saw the album. */
    onseen?: (albumId: string) => void;
    /** What the member chose from the menu of this album before it was open. */
    step?: AlbumStep | null;
    /** The step was taken, or there is no album to take it with. */
    onstepped?: (() => void) | undefined;
  } = $props();

  /** The album's photos are on screen. A failure only leaves the album marked as new. */
  async function shown(): Promise<void> {
    const at = album;
    if (!at?.read_at) return;
    try {
      if (await markSeen(api, at.id, at.read_at, signal)) onseen?.(at.id);
    } catch {
      // The next visit says it again.
    }
  }

  /** Kept while the screen is on one album, however often its photos are listed again. */
  let visit = $state.raw(newVisit());
  let visited: string | null = null;

  let section: HTMLElement | undefined = $state();
  let heading: HTMLElement | undefined = $state();
  let status: "loading" | "ready" | "error" | "unavailable" = $state("loading");
  let album: AlbumDetailData | null = $state(null);
  /** The photos the album shows, as its list has loaded them; Download waits for one. */
  let listed: readonly TimelineAsset[] = $state.raw([]);
  /** Whether that is all of the album, so that its dates and counts are known. */
  let whole = $state(false);
  /** What the server says the whole album holds, for while not all of it is loaded. */
  let totals: AlbumTotals | null = $state.raw(null);
  let editing = $state(false);
  let adding = $state(false);
  /** Files of the computer that wait in the Add photos dialog. */
  let staged = $state.raw<readonly File[]>([]);
  const canUpload = uploading();
  /** Counts the adds that worked: the photos are listed again, from the start. */
  let adds = $state(0);
  let problem: ProblemError | null = $state(null);
  /** The household's names, once read, for an album more than one person has to do with. */
  let names: ReadonlyMap<string, string> | null = $state.raw(null);
  const ownerName = $derived.by(() =>
    album && album.role !== "owner" && album.owner
      ? (names?.get(album.owner) ?? null)
      : null,
  );
  const me = callerId();
  /** Who else can see the album, by name; told only to whom the server tells it. */
  const people = $derived.by(() => {
    if (!album?.audience || album.audience.everyone) return [];
    const others = new SvelteSet([
      ...(album.owner ? [album.owner] : []),
      ...album.audience.accounts,
    ]);
    if (me !== null) others.delete(me);
    return [...others].flatMap((other) => names?.get(other) ?? []);
  });

  /** A drop only stages: the dialog says who will see the photos before anything is sent. */
  function drop(event: DragEvent): void {
    const files = [...(event.dataTransfer?.files ?? [])];
    if (files.length === 0 || !canUpload() || !album || !offersAdding(album))
      return;
    event.preventDefault();
    staged = [...staged, ...files];
    adding = true;
  }

  /**
   * Uploads into this album finish while the screen is up: once none of them is under way, the
   * album is listed and read again.
   */
  const landed = new SvelteSet<string>();
  $effect(() => {
    // What landed before this screen opened is in what it reads anyway.
    for (const item of uploads.items)
      if (item.state === "done") landed.add(item.id);
    return uploads.subscribe(() => {
      const mine = uploads.items.filter(
        (item) => item.album !== null && item.album === album?.id,
      );
      const busy = mine.some((item) =>
        ["queued", "uploading", "adding"].includes(item.state),
      );
      const fresh = mine.filter(
        (item) => item.state === "done" && !landed.has(item.id),
      );
      if (busy || fresh.length === 0 || !album) return;
      for (const item of fresh) landed.add(item.id);
      onadded?.(album.id);
      adds += 1;
      onannounce(texts.added(fresh.length));
      void reread();
    });
  });

  /** Whether a photo is in the member's library; without a name to it, it is the album owner's. */
  const isOwn = (asset: TimelineAsset): boolean =>
    asset.added_by ? asset.added_by === me : album?.role === "owner";
  const mayRemove = (asset: TimelineAsset): boolean =>
    album?.role === "owner" || isOwn(asset);
  /** The owner's own photos go without a word, so an album nobody adds to reads as it always did. */
  function addedBy(asset: TimelineAsset): string | null {
    if (!asset.added_by) return null;
    if (asset.added_by === me)
      return album?.role === "owner" ? null : texts.you;
    if (!names?.size) return null;
    return names.get(asset.added_by) ?? texts.someone;
  }
  const emptyText = $derived.by(() =>
    album?.role === "owner"
      ? texts.empty.owner
      : album && mayContribute(album)
        ? texts.empty.contributor
        : texts.empty.viewer,
  );

  /** The read that counts: an answer for any other album, or one after a retry, is dropped. */
  let current = 0;
  let controller: AbortController | null = null;

  $effect(() => {
    const wanted = id;
    untrack(() => {
      void load(wanted);
    });
    return () => {
      controller?.abort();
    };
  });

  async function load(wanted: string | null): Promise<void> {
    controller?.abort();
    current += 1;
    const mine = current;
    if (wanted !== visited) {
      visit = newVisit();
      visited = wanted;
    }
    editing = false;
    adding = false;
    album = null;
    listed = [];
    whole = false;
    totals = null;
    names = null;
    problem = null;
    if (wanted === null) {
      status = "unavailable";
      await settle(mine);
      return;
    }
    status = "loading";
    const own = new AbortController();
    controller = own;
    try {
      const found = await getAlbum(
        api,
        wanted,
        AbortSignal.any([signal, own.signal]),
        texts.loadFailed,
      );
      if (mine !== current) return;
      album = found;
      status = "ready";
      if (found.role !== "owner" || found.audience) void readNames(mine);
    } catch (error) {
      if (mine !== current || signal.aborted || own.signal.aborted) return;
      if (
        error instanceof ProblemError &&
        (error.status === 404 || error.status === 403)
      ) {
        status = "unavailable";
      } else {
        problem = asProblem(error);
        status = "error";
      }
    }
    await settle(mine);
  }

  let sharing: { show: () => void } | undefined = $state();
  let leaving: { ask: () => Promise<void> } | undefined = $state();
  // The window is named after the open album too, for its title line and its place in the dock.
  const photos = windowTexts.timeline.photos;
  const named = $derived.by(() =>
    album ? `${photos} · ${album.title}` : photos,
  );
  $effect(() => {
    ctx.window.setTitle(named);
  });
  $effect(() => () => {
    ctx.window.setTitle(photos);
  });
  /** What the page and the menu of the album both offer. */
  const offered = $derived.by(() =>
    status === "ready" && album
      ? albumActions(album, {
          sharing: features.sharing,
          download: listed.length > 0 && offersDownload(ctx),
        })
      : [],
  );

  /** Below the compact breakpoint the way back is an icon, and the row reaches into the margins. */
  let width = $state(0);
  const narrow = $derived(width > 0 && width < 496);
  /** The cover has no room for the people the album is shared with. */
  const slim = $derived(width > 0 && width <= 480);
  function measured(node: HTMLElement): (() => void) | undefined {
    if (typeof ResizeObserver === "undefined") return;
    const measure = (): void => {
      width = node.clientWidth;
    };
    // Read now as well: until the first report the page would show the wide row, and replace it
    // under whoever has just reached for one of its buttons.
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }
  let download: { start: () => void } | undefined = $state();
  const menuButton = (): HTMLElement | null | undefined =>
    section?.querySelector<HTMLElement>(
      "[data-album-actions] [aria-haspopup=menu]",
    );
  const more = $derived(
    offered
      .filter(
        (action) =>
          action === "edit" || action === "download" || action === "leave",
      )
      .map((action): MenuItem => ({
        id: action,
        label: labels[action],
        danger: action === "leave",
        onselect: () => {
          if (action === "download") download?.start();
          else if (action === "edit") editing = true;
          else void leaving?.ask();
        },
      })),
  );

  $effect(() => {
    if (step?.id !== id || status === "loading") return;
    const { action } = step;
    untrack(() => {
      onstepped?.();
      void take(action);
    });
  });

  /** The heading has the focus first, so that is where it returns to from a dialog. */
  async function take(action: AlbumStep["action"]): Promise<void> {
    const mine = current;
    await settle(mine);
    if (
      mine !== current ||
      signal.aborted ||
      !album ||
      !offered.includes(action)
    )
      return;
    if (action === "edit") editing = true;
    else if (action === "add") adding = offersAdding(album);
    else if (action === "share") sharing?.show();
    else void leaving?.ask();
  }

  /** Names are a nicety: without them the lines "Shared by" and "Added by" are left out. */
  async function readNames(mine: number): Promise<void> {
    const found = await memberNames(api, signal);
    if (mine === current) names = found;
  }

  /**
   * Reads the album again after an edit was refused as stale, so the next save holds the revision it
   * should and the header shows what is there now. An answer for an album the screen has left is
   * dropped, and one older than what the screen shows changes nothing: it is the album as it was.
   */
  async function reread(): Promise<AlbumDetailData | null> {
    const wanted = album?.id;
    if (wanted === undefined) return null;
    const sentAt = stamp();
    try {
      const fresh = await getAlbum(api, wanted, signal, texts.loadFailed);
      const shown = album;
      if (shown?.id !== wanted) return null;
      if (fresh.revision < shown.revision) return shown;
      album = fresh;
      // The list's entry says what the album says now, whether or not the dialog is kept.
      onedited(fresh, sentAt);
      return fresh;
    } catch {
      return null;
    }
  }

  /** The edit's answer is the album now: its header, the list's entry and the status region. */
  function saved(edited: AlbumDetailData, late: boolean, sentAt: number): void {
    const shown = album;
    // An answer older than the screen shows is the album as it was: it has nothing to say now.
    if (shown?.id === edited.id && edited.revision < shown.revision) return;
    onedited(edited, sentAt);
    if (late || shown?.id !== edited.id) return;
    album = edited;
    onannounce(texts.saved);
  }

  /**
   * A cover change's answer is the album now: its header and the list's entry. It says nothing of its
   * own: the viewer's status region or the page's carries the one message the change comes to.
   */
  function covered(edited: AlbumDetailData, sentAt: number): void {
    const shown = album;
    if (shown?.id === edited.id && edited.revision < shown.revision) return;
    onedited(edited, sentAt);
    if (shown?.id === edited.id) album = edited;
  }

  /** A failure without a problem of its own is an internal one, which offers "Try again". */
  const asProblem = (error: unknown): ProblemError =>
    error instanceof ProblemError && error.type !== "about:blank"
      ? error
      : new ProblemError(
          {
            type: "urn:stube:problem:internal",
            title:
              error instanceof ProblemError ? error.title : texts.loadFailed,
            status: error instanceof ProblemError ? error.status : 500,
          },
          new Response(null, { status: 500 }),
        );

  /** Focus fell to the page: whatever held it is gone. */
  const focusLost = (): boolean =>
    document.activeElement === null || document.activeElement === document.body;

  /** The heading takes focus once there is something to read, unless the member went elsewhere. */
  async function settle(mine: number): Promise<void> {
    await tick();
    if (mine !== current || signal.aborted) return;
    if (focusLost() || section?.contains(document.activeElement))
      heading?.focus();
  }

  /**
   * The photos met a cursor the album's new sort refused. The album is read again, and the answer
   * is one of three. `"left"`: the member went elsewhere meanwhile (another album, the list, a retry
   * of this one), so nothing is said and no focus moves. `"changed"`: the sort is another; the
   * photos are replaced by a listing for it, which removes whatever held focus in the old one (the
   * viewer among it), so this screen says so once and the heading takes the focus the page was left
   * with. `"same"`: the sort is the same, or the album could not be read; the photos start over.
   * Focus that is anywhere else (a dialog still open) stays where it is.
   */
  async function stale(): Promise<"changed" | "same" | "left"> {
    const mine = current;
    const wanted = album?.id;
    const own = controller;
    const before = album?.sort;
    const left = (): boolean =>
      signal.aborted ||
      mine !== current ||
      own === null ||
      own.signal.aborted ||
      album?.id !== wanted;
    const fresh = await reread();
    if (left()) return "left";
    if (fresh === null || before === undefined || fresh.sort === before)
      return "same";
    onannounce(texts.reordered);
    await tick();
    if (!left() && focusLost()) heading?.focus();
    return "changed";
  }
</script>

{#snippet audience()}
  <AlbumPeople {people} everyone={album?.audience?.everyone === true} />
{/snippet}

<section
  bind:this={section}
  class="detail"
  aria-label={texts.title}
  aria-busy={status === "loading" || undefined}
  data-album-detail
  ondrop={drop}
  {@attach measured}
>
  <div class={["head", { narrow }]} data-album-actions>
    {#if !sidebar}
      <span class="back">
        {#if narrow}
          <IconButton label={texts.back} icon="chevron-left" onclick={onback} />
        {:else}
          <Button variant="quiet" onclick={onback}>{texts.back}</Button>
        {/if}
      </span>
    {/if}
    {#if album && offered.includes("add") && offersAdding(album)}
      <Button
        aria-label={labels.add}
        onclick={() => {
          adding = true;
        }}
      >
        {narrow ? labels.addShort : labels.add}
      </Button>
    {/if}
    {#if album && offered.includes("edit")}
      {#if offered.includes("share")}
        <ShareAlbum
          bind:this={sharing}
          {ctx}
          id={album.id}
          title={album.title}
          short={narrow}
          notShown={album.not_shown_to_others}
          adding={album.audience != null}
          onopen={() => {
            void reread();
          }}
          onchange={(sharedId: string) => {
            onsharechange?.(sharedId);
            if (album?.id === sharedId) void reread();
          }}
        />
      {/if}
    {:else if album && offered.includes("leave")}
      <LeaveAlbum
        bind:this={leaving}
        {api}
        {signal}
        id={album.id}
        title={album.title}
        notShown={album.not_shown_to_others}
        behind={!!album.owner && !!names?.size && !names.has(album.owner)}
        onleft={() => {
          onannounce(texts.left(album?.title));
          onback();
        }}
      />
    {/if}
    {#if album && more.length > 0}
      <span>
        <MenuButton label={texts.moreActions} icon="more" items={more} />
      </span>
    {/if}
    <!-- The menu starts it; only what comes of it shows here. -->
    {#if album && offered.includes("download")}
      <Download
        bind:this={download}
        {api}
        {signal}
        target={{ album: album.id }}
        label={labels.download}
        locale={ctx.session.locale}
        opener={menuButton}
      />
    {/if}
  </div>
  {#if status === "loading"}
    <div class="state"><Spinner label={texts.loading} /></div>
  {:else if status === "ready" && album}
    <div class="top">
      <AlbumCover
        {api}
        title={album.title}
        cover={album.cover ?? null}
        contents={withNews(
          whole
            ? contentsLine(listed, ctx.session.locale, texts)
            : totalsLine(totals, ctx.session.locale, texts),
          totals,
          windowTexts,
        )}
        {people}
        everyone={album.audience?.everyone === true}
        narrow={slim}
        empty={whole && listed.length === 0}
        bind:heading
      />
    </div>
    {#if album.role !== "owner" && ownerName}<p class="owner">
        {texts.sharedBy(ownerName)}
      </p>{/if}
    {#if album.description}<p class="description">{album.description}</p>{/if}
    {const opened = $derived(album)}
    <Lazy
      load={() => import("./EditAlbumDialog.svelte")}
      wanted={editing}
      reload={staged.length === 0}
      onfailed={() => {
        editing = false;
      }}
    >
      {#snippet children({ default: EditAlbumDialog })}
        <EditAlbumDialog
          bind:open={editing}
          {api}
          {signal}
          album={album ?? opened}
          onsaved={saved}
          onrefresh={reread}
        />
      {/snippet}
    </Lazy>
    {#if offersAdding(album)}
      {const target = $derived(album.id)}
      {const name = $derived(album.title)}
      <Lazy
        load={() => import("./AddPhotos.svelte")}
        wanted={adding}
        reload={staged.length === 0}
        onfailed={() => {
          adding = false;
        }}
      >
        {#snippet children({ default: AddPhotos })}
          <AddPhotos
            bind:open={adding}
            bind:staged
            {api}
            locale={ctx.session.locale}
            {signal}
            id={target}
            title={name}
            onadded={(message: string) => {
              onadded?.(target);
              if (album?.id !== target) return;
              adds += 1;
              onannounce(message);
              void reread();
            }}
            onrefused={() => {
              if (album?.id === target) void load(target);
            }}
          />
        {/snippet}
      </Lazy>
    {/if}
    {#key `${album.id}:${album.sort}:${String(adds)}`}
      <AlbumPhotos
        {api}
        {signal}
        id={album.id}
        sort={album.sort}
        {openFile}
        {onannounce}
        ontoast={(message: string) => {
          ctx.toast(message);
        }}
        ontitle={() => {
          heading?.focus();
        }}
        onshown={shown}
        {visit}
        oncount={(
          items: readonly TimelineAsset[],
          all: boolean,
          said: AlbumTotals | null,
        ) => {
          listed = items;
          whole = all;
          totals = said;
        }}
        onstale={stale}
        {onremovalstart}
        {onremovalsettled}
        empty={emptyText}
        beside={slim && (people.length > 0 || album.audience?.everyone)
          ? audience
          : undefined}
        {mayRemove}
        {isOwn}
        {addedBy}
        onremoved={() => {
          void reread();
        }}
        canSetCover={album.role === "owner"}
        canAdd={canUseAlbums(ctx.session)}
        canDownload={offersDownload(ctx)}
        locale={ctx.session.locale}
        albumRevision={album.revision}
        onrefresh={reread}
        oncovered={covered}
      />
    {/key}
  {:else if status === "unavailable"}
    <div class="state">
      <h1 class="title" tabindex="-1" data-album-heading bind:this={heading}>
        {texts.unavailable}
      </h1>
    </div>
  {:else if status === "error" && problem}
    <h1 class="title" tabindex="-1" data-album-heading bind:this={heading}>
      {texts.title}
    </h1>
    <div class="state">
      <ProblemView
        {problem}
        onretry={() => {
          void load(id);
        }}
      />
    </div>
  {/if}
</section>

<style>
  .detail {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
    padding: var(--space-4) var(--space-6);
    overflow-y: auto;
  }
  .head {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: flex-end;
    /* Kept while the album loads, so that nothing under it moves. */
    min-block-size: var(--control-md);
  }
  /* The row reaches into the side margins, so that it is one row at 320 px too; what is said below
     it stays in line with the page. */
  .head.narrow {
    margin-inline: calc(-1 * var(--space-3));
    gap: var(--space-1);
  }
  .head.narrow :global(:is([data-download-note], .notice)) {
    box-sizing: border-box;
    padding-inline: var(--space-3);
  }
  /* The way back on one side, what one can do with the album on the other. */
  .back {
    margin-inline-end: auto;
  }
  /* The cover reaches both sides of the page. */
  .top {
    flex: none;
    margin-inline: calc(-1 * var(--space-6));
  }
  .title {
    margin: 0;
    overflow-wrap: anywhere;
    outline: none;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .owner,
  .description {
    margin: 0;
    overflow-wrap: anywhere;
    color: var(--ink-muted);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .state {
    display: grid;
    flex: 1;
    place-items: center;
  }
</style>
