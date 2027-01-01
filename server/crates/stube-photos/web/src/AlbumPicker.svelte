<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import {
    Button,
    Dialog,
    focusedElement,
    Icon,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import {
    listAlbums,
    listContributable,
    mayContribute,
    type AlbumSummary,
    type PickerOutcome,
  } from "./albums.ts";
  import { sharedCaption } from "./album-text.ts";
  import { addAlbumTexts } from "./texts/add-en.ts";
  import { photosTexts } from "./texts/index.ts";
  import { albumsTexts } from "./texts/albums-en.ts";
  import AudienceNote from "./AudienceNote.svelte";
  import { memberNames } from "./members.ts";
  import NewAlbumDialog from "./NewAlbumDialog.svelte";

  let {
    open = $bindable(false),
    api,
    signal,
    onsubmit,
    ondone,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** Adds to the chosen album; the picker closes when it answers ok. */
    onsubmit: (album: AlbumSummary) => Promise<PickerOutcome>;
    /** The add worked and the picker has closed, focus back where it was; `message` is the news. */
    ondone?: (message: string) => void;
  } = $props();

  const texts = albumsTexts();
  const words = addAlbumTexts();
  const windowTexts = photosTexts();
  const group = $props.id();
  let form: HTMLFormElement | undefined = $state();
  let list: HTMLElement | undefined = $state();
  let items: readonly AlbumSummary[] = $state([]);
  let nextCursor: string | null = $state(null);
  /** The albums others let the member add to, and the names of who shares them. */
  let shared: readonly AlbumSummary[] = $state.raw([]);
  let names: ReadonlyMap<string, string> = $state.raw(new Map());
  let sharedFailed = $state(false);
  /** Whether the people who will see the photos are on screen, for an album someone shares. */
  let audienceKnown = $state(false);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  /** The album the add goes to; it can be one the list does not show (made while it was read). */
  let chosen: AlbumSummary | null = $state(null);
  let message: string | null = $state(null);
  let retrying = $state(false);
  let creating = $state(false);
  /** The news of an add that worked, for the moment the dialog has closed. */
  let done: string | null = null;
  /**
   * The album a create made in this opening, with the number of list reads started by then. A read
   * that started before it may not know the album, so it is added to that list; a read that started
   * after it is the truth, and an album it omits is gone.
   */
  let made: { readonly album: AlbumSummary; readonly after: number } | null =
    null;
  let reads = 0;
  /**
   * Counts the New album dialogs opened or dismissed. Each dialog's callbacks carry the count they
   * were made for, so a create that answers after its dialog was replaced is dropped.
   */
  let createSeq = $state(0);
  let createSession = 0;
  /** The dialog whose create has reported its album; closing it afterwards is the normal end. */
  let deliveredSeq = 0;
  /** The dialog that was closed before its create reported: whatever it reports is not wanted. */
  let abandonedSeq = 0;

  /** Counts the openings, closings and re-reads; an answer for an earlier one is dropped. */
  let session = $state(0);
  /** The session whose add is running. */
  let pending: number | null = $state(null);
  const submitting = $derived(pending === session);
  const ready = $derived(
    chosen !== null && (!mayContribute(chosen) || audienceKnown),
  );

  let wasOpen = false;
  $effect(() => {
    const now = open;
    if (now !== wasOpen) {
      untrack(() => {
        session += 1;
        if (!now) {
          creating = false;
          createSeq += 1;
        } else {
          chosen = null;
          made = null;
          message = null;
          retrying = false;
          done = null;
          void load(false);
        }
      });
    }
    wasOpen = now;
  });

  // Escape would close the dialog on an add that has not answered yet.
  $effect(() => {
    const dialog = form?.closest("dialog");
    if (!dialog) return;
    const keep = (event: Event) => {
      if (submitting) event.preventDefault();
    };
    // A second Escape after a refused one closes a dialog in Chromium whatever `cancel` said; only
    // refusing the key itself holds it.
    const keepKey = (event: KeyboardEvent) => {
      if (submitting && event.key === "Escape") event.preventDefault();
    };
    dialog.addEventListener("cancel", keep);
    dialog.addEventListener("keydown", keepKey);
    return () => {
      dialog.removeEventListener("cancel", keep);
      dialog.removeEventListener("keydown", keepKey);
    };
  });

  /** Marks a control busy without taking it out of the focus order, as `disabled` would. */
  const busy = (el: HTMLElement): void => {
    if (submitting) el.setAttribute("aria-disabled", "true");
    else el.removeAttribute("aria-disabled");
  };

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

  /** Puts focus on the first album, or on the list itself when there is none. */
  async function focusList(mine: number): Promise<void> {
    await tick();
    if (mine !== session) return;
    (form?.querySelector<HTMLElement>("input[data-album-id]") ?? list)?.focus();
  }

  /** The albums others let the member add to; without them the member's own are still there. */
  async function loadShared(): Promise<void> {
    const mine = session;
    shared = [];
    sharedFailed = false;
    try {
      const found = await listContributable(api, signal);
      const known = found.length > 0 ? await memberNames(api, signal) : names;
      if (mine !== session) return;
      names = known;
      shared = found;
    } catch {
      if (!signal.aborted && mine === session) sharedFailed = true;
    }
  }

  async function load(refocus: boolean): Promise<void> {
    void loadShared();
    const mine = session;
    const read = ++reads;
    status = "loading";
    problem = null;
    more = "idle";
    try {
      const page = await listAlbums(api, null, signal);
      if (mine !== session) return;
      const known = made !== null && read <= made.after ? made.album : null;
      if (made !== null && known === null) made = null;
      items =
        known !== null && !page.items.some((item) => item.id === known.id)
          ? [known, ...page.items]
          : page.items;
      nextCursor = page.nextCursor;
      status = "ready";
    } catch (error) {
      if (signal.aborted || mine !== session) return;
      problem = asProblem(error);
      status = "error";
    }
    // The list the member was on is gone; focus must not fall back to the page behind.
    if (refocus) await focusList(mine);
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    const mine = session;
    more = "loading";
    try {
      const page = await listAlbums(api, nextCursor, signal);
      if (mine !== session) return;
      // Only a button that still holds focus when the page arrives hands it on.
      const holdsFocus =
        form?.querySelector("[data-more]")?.contains(focusedElement()) ?? false;
      // A page can repeat an album that a write moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      const fresh = page.items.filter((item) => !shown.has(item.id));
      items = [...items, ...fresh];
      nextCursor = page.nextCursor;
      more = "idle";
      // The button goes with the last page, and took its focus along.
      if (holdsFocus && page.nextCursor === null) {
        await tick();
        if (mine === session)
          focusAlbum(fresh[0]?.id ?? chosen?.id ?? items[0]?.id ?? "");
      }
    } catch {
      if (signal.aborted || mine !== session) return;
      more = "error";
    }
  }

  function focusAlbum(id: string): void {
    const radio = form?.querySelector<HTMLElement>(
      `input[data-album-id="${id}"]`,
    );
    (radio ?? list)?.focus();
  }

  function choose(album: AlbumSummary): void {
    chosen = album;
    message = null;
    retrying = false;
  }

  /** Puts focus on the Add button, where a failed add leaves the member to try again. */
  async function focusAdd(mine: number): Promise<void> {
    await tick();
    if (mine === session)
      form
        ?.closest("dialog")
        ?.querySelector<HTMLElement>("[data-add]")
        ?.focus();
  }

  async function submit(album: AlbumSummary | null = chosen): Promise<void> {
    if (submitting || !album || (mayContribute(album) && !audienceKnown))
      return;
    const mine = session;
    pending = mine;
    message = null;
    try {
      const outcome = await onsubmit(album);
      if (mine !== session) return;
      if (outcome.ok) {
        done = outcome.message ?? "";
        open = false;
        return;
      }
      message = outcome.message;
      retrying = outcome.retry === true;
      if (outcome.refresh) {
        chosen = null;
        session += 1;
        void load(true);
      } else void focusAdd(mine);
    } catch {
      if (mine !== session) return;
      message = windowTexts.add.notAdded;
      retrying = true;
      void focusAdd(mine);
    } finally {
      if (pending === mine) pending = null;
    }
  }

  function closed(): void {
    const news = done;
    done = null;
    if (news !== null) ondone?.(news);
  }

  /** Whether a callback of the New album dialog made for `token` still belongs to this picker. */
  const current = (token: number): boolean =>
    token === createSeq &&
    token !== abandonedSeq &&
    open &&
    createSession === session &&
    !signal.aborted;

  /** The album a create made is listed first and chosen, and the add to it follows. */
  function created(album: AlbumSummary, token: number): void {
    if (!current(token)) return;
    deliveredSeq = token;
    made = { album, after: reads };
    items = [album, ...items.filter((item) => item.id !== album.id)];
    choose(album);
    void submit(album);
  }

  function newAlbum(): void {
    if (submitting) return;
    createSeq += 1;
    createSession = session;
    creating = true;
  }
</script>

{#snippet row(album: AlbumSummary, caption: string)}
  <label class={["row", { stacked: mayContribute(album) }]}>
    <input
      type="radio"
      name={group}
      data-album-id={album.id}
      checked={chosen?.id === album.id}
      {@attach busy}
      onclick={(event) => {
        if (submitting) event.preventDefault();
      }}
      onkeydown={(event) => {
        if (submitting && event.key.startsWith("Arrow")) event.preventDefault();
      }}
      onchange={() => {
        choose(album);
      }}
    />
    <span class="title">{album.title}</span>
    <span class="count">{caption}</span>
  </label>
{/snippet}

<Dialog bind:open title={words.title} onclose={closed}>
  <form
    bind:this={form}
    class="form"
    aria-busy={submitting || undefined}
    onsubmit={(event) => {
      event.preventDefault();
      void submit();
    }}
  >
    <div
      bind:this={list}
      role="group"
      aria-label={words.albums}
      tabindex="-1"
      class="list"
    >
      {#if status === "loading"}
        <div class="state"><Spinner label={texts.loading} /></div>
      {:else if status === "error" && problem}
        <ProblemView
          {problem}
          onretry={() => {
            void load(true);
          }}
        />
      {:else if items.length === 0}
        <p class="empty">{words.none}</p>
      {:else}
        <fieldset class="albums">
          <legend class="legend">{words.choose}</legend>
          {#each items as album (album.id)}{@render row(
              album,
              texts.items(album.count),
            )}{/each}
        </fieldset>
        <div role="status">
          {#if more === "error"}<p class="count">{words.moreFailed}</p>{/if}
        </div>
        {#if nextCursor !== null}
          <div data-more>
            <Button loading={more === "loading"} onclick={showMore}>
              {texts.more}
            </Button>
          </div>
        {/if}
      {/if}
      {#if shared.length > 0}
        <fieldset class="albums">
          <legend class="legend">{texts.sharedWithMe}</legend>
          {#each shared as album (album.id)}{@render row(
              album,
              sharedCaption(album, names, texts),
            )}{/each}
        </fieldset>
      {:else if sharedFailed}
        <p class="count" role="status">{words.sharedFailed}</p>
      {/if}
    </div>
    {#if chosen && mayContribute(chosen)}
      {#key chosen.id}
        <AudienceNote
          {api}
          {signal}
          id={chosen.id}
          bind:ready={audienceKnown}
        />
      {/key}
    {/if}
    <div role="alert">
      {#if message}<p class="message">
          <Icon name="error" size="sm" />{message}
        </p>{/if}
    </div>
  </form>
  {#snippet actions()}
    <Button {@attach busy} onclick={newAlbum}>{texts.newAlbum}</Button>
    <Button
      {@attach busy}
      onclick={() => {
        if (!submitting) open = false;
      }}
    >
      {words.cancel}
    </Button>
    <Button
      variant="primary"
      data-add
      disabled={!ready}
      loading={submitting}
      onclick={() => void submit()}
    >
      {retrying ? words.retry : words.add}
    </Button>
  {/snippet}
</Dialog>

{#each [createSeq] as token (token)}
  <NewAlbumDialog
    bind:open={
      () => creating && token === createSeq,
      (value) => {
        if (token !== createSeq) return;
        if (!value && deliveredSeq !== token) abandonedSeq = token;
        creating = value;
      }
    }
    {api}
    {signal}
    oncreated={(album: AlbumSummary) => {
      created(album, token);
    }}
    onfocus={(album: AlbumSummary) => {
      if (!current(token)) return;
      // An add that already failed has put focus on Retry, where the member is; the dialog that
      // just closed took it to New album, and it goes back instead of to the new album.
      if (retrying || message !== null) void focusAdd(session);
      else focusAlbum(album.id);
    }}
    onfailed={(text: string) => {
      if (current(token)) message = text;
    }}
  />
{/each}

<style>
  .form {
    display: grid;
    gap: var(--space-4);
  }
  .list {
    display: grid;
    gap: var(--space-4);
    outline: none;
  }
  .state {
    display: grid;
    place-items: center;
  }
  .albums {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: 0;
    max-height: 50vh;
    overflow-y: auto;
  }
  .legend {
    padding: 0;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    min-height: var(--space-10);
    cursor: pointer;
  }
  /* Who shares it makes the caption long, so it goes under the title. */
  .row.stacked {
    display: grid;
    grid-template-columns: auto 1fr;
  }
  .row.stacked .count {
    grid-column: 2;
  }
  .title {
    flex: 1;
  }
  .count,
  .empty {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .message {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
</style>
