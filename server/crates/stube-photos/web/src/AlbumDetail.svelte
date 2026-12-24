<script lang="ts">
  import { tick, untrack } from "svelte";
  import { ProblemError } from "@stube/sdk";
  import type { ApiAccess, ModuleContext } from "@stube/sdk";
  import { Button, ProblemView, Spinner } from "@stube/ui";
  import AddPhotos from "./AddPhotos.svelte";
  import AlbumPhotos from "./AlbumPhotos.svelte";
  import EditAlbumDialog from "./EditAlbumDialog.svelte";
  import { features } from "./features.ts";
  import LeaveAlbum from "./LeaveAlbum.svelte";
  import { memberNames } from "./members.ts";
  import ShareAlbum from "./ShareAlbum.svelte";
  import { getAlbum, mayContribute, stamp, type AlbumDetail as AlbumDetailData } from "./albums.ts";

  /**
   * One album: a way back, its title and description. `id` is `null` for a route that names no
   * album, which is as unavailable as an album that is gone or that the member may not see; the two
   * are worded alike, so the screen never tells more than an answer does.
   */
  let {
    ctx,
    api,
    signal,
    id,
    onback,
    openFile,
    onannounce,
    onedited,
    onremovalstart,
    onremovalsettled,
    onsharechange,
  }: {
    ctx: ModuleContext;
    api: ApiAccess;
    signal: AbortSignal;
    id: string | null;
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
  } = $props();

  let section: HTMLElement | undefined = $state();
  let heading: HTMLElement | undefined = $state();
  let status: "loading" | "ready" | "error" | "unavailable" = $state("loading");
  let album: AlbumDetailData | null = $state(null);
  let editing = $state(false);
  let adding = $state(false);
  /** Counts the adds that worked: the photos are listed again, from the start. */
  let adds = $state(0);
  let problem: ProblemError | null = $state(null);
  /** Who shared the album, once the household's names are read; empty for an album of the member's own. */
  let ownerName: string | null = $state(null);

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
    editing = false;
    adding = false;
    album = null;
    ownerName = null;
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
      const found = await getAlbum(api, wanted, AbortSignal.any([signal, own.signal]));
      if (mine !== current) return;
      album = found;
      status = "ready";
      if (found.role !== "owner" && found.owner) void nameOwner(found.owner, mine);
    } catch (error) {
      if (mine !== current || signal.aborted || own.signal.aborted) return;
      if (error instanceof ProblemError && (error.status === 404 || error.status === 403)) {
        status = "unavailable";
      } else {
        problem = asProblem(error);
        status = "error";
      }
    }
    await settle(mine);
  }

  /** The owner's name is a nicety: without it the line "Shared by" is left out. */
  async function nameOwner(owner: string, mine: number): Promise<void> {
    const names = await memberNames(api, signal);
    if (mine === current) ownerName = names.get(owner) ?? null;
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
      const fresh = await getAlbum(api, wanted, signal);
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
    onannounce("Album saved");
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
            title: error instanceof ProblemError ? error.title : "The album could not be loaded",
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
    if (focusLost() || section?.contains(document.activeElement)) heading?.focus();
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
    if (fresh === null || before === undefined || fresh.sort === before) return "same";
    onannounce("This album's order changed. Showing it from the start.");
    await tick();
    if (!left() && focusLost()) heading?.focus();
    return "changed";
  }
</script>

<section
  bind:this={section}
  class="detail"
  aria-label="Album"
  aria-busy={status === "loading" || undefined}
  data-album-detail
>
  <div class="head">
    <Button variant="quiet" onclick={onback}>Back to Albums</Button>
    {#if status === "ready" && album?.role === "owner"}
      <Button
        onclick={() => {
          editing = true;
        }}
      >
        Edit album
      </Button>
      {#if features.sharing}
        <ShareAlbum
          {ctx}
          id={album.id}
          title={album.title}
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
    {:else if status === "ready" && album}
      {#if mayContribute(album)}
        <Button
          onclick={() => {
            adding = true;
          }}>Add photos</Button
        >
      {/if}
      <LeaveAlbum
        {api}
        {signal}
        id={album.id}
        title={album.title}
        onleft={() => {
          onannounce(`You left “${album?.title ?? "the album"}”`);
          onback();
        }}
      />
    {/if}
  </div>
  {#if status === "loading"}
    <div class="state"><Spinner label="Loading album" /></div>
  {:else if status === "ready" && album}
    <h1 class="title" tabindex="-1" data-album-heading bind:this={heading}>{album.title}</h1>
    {#if album.role !== "owner" && ownerName}<p class="owner">Shared by {ownerName}</p>{/if}
    {#if album.description}<p class="description">{album.description}</p>{/if}
    <EditAlbumDialog
      bind:open={editing}
      {api}
      {signal}
      {album}
      onsaved={saved}
      onrefresh={reread}
    />
    {#if mayContribute(album)}
      {@const target = album.id}
      <AddPhotos
        bind:open={adding}
        {api}
        {signal}
        id={target}
        title={album.title}
        onadded={(message: string) => {
          if (album?.id !== target) return;
          adds += 1;
          onannounce(message);
        }}
      />
    {/if}
    {#key `${album.id}:${album.sort}:${String(adds)}`}
      <AlbumPhotos
        {api}
        {signal}
        id={album.id}
        {openFile}
        {onannounce}
        ontitle={() => {
          heading?.focus();
        }}
        onstale={stale}
        {onremovalstart}
        {onremovalsettled}
        canRemove={album.role === "owner"}
        canChangeState={album.role === "owner"}
        onremoved={() => {
          void reread();
        }}
        canSetCover={album.role === "owner"}
        albumRevision={album.revision}
        onrefresh={reread}
        oncovered={covered}
      />
    {/key}
  {:else if status === "unavailable"}
    <div class="state">
      <h1 class="title" tabindex="-1" data-album-heading bind:this={heading}>
        This album isn't available
      </h1>
    </div>
  {:else if status === "error" && problem}
    <h1 class="title" tabindex="-1" data-album-heading bind:this={heading}>Album</h1>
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
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: space-between;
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
