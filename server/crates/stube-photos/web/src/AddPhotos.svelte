<script lang="ts">
  import { untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { ApiAccess, ProblemError } from "@stube/sdk";
  import {
    Button,
    Dialog,
    EmptyState,
    focusedElement,
    Icon,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import {
    addOutcome,
    addSummary,
    addToAlbum,
    createAddKeyHolder,
    readProblem,
    retriesWithSameKey,
  } from "./albums.ts";
  import AudienceNote from "./AudienceNote.svelte";
  import MorePhotos from "./MorePhotos.svelte";
  import PhotoTile from "./PhotoTile.svelte";
  import { ACCEPT } from "./upload-destination.ts";
  import { uploading } from "./upload-context.ts";
  import { uploads } from "./uploads.ts";
  import { addAlbumTexts } from "./texts/add-en.ts";
  import { photosTexts } from "./texts/index.ts";
  import {
    empty,
    extend,
    SELECTION_CAP,
    toggle,
    type Change,
    type Selection,
  } from "./selection.ts";
  import {
    fetchBucketContents,
    fetchBuckets,
    gridGeometry,
    tileId,
    type TimelineAsset,
    type TimelineBucket,
  } from "./timeline.ts";

  /** Chooses photos of the member's own library, newest month first, for an album of theirs or shared with them. */
  let {
    open = $bindable(false),
    staged = $bindable([]),
    api,
    locale,
    signal,
    id,
    title,
    onadded,
    onrefused,
  }: {
    open?: boolean;
    /** Files of the computer that wait to be uploaded into the album; a drop puts them here. */
    staged?: readonly File[];
    api: ApiAccess;
    /** The member's language, for dates. */
    locale?: string | undefined;
    signal: AbortSignal;
    /** The global album id. */
    id: string;
    title: string;
    /** The server took the photos, also when the dialog was closed meanwhile; `message` is the news. */
    onadded: (message: string) => void;
    /** The dialog was closed after the server said the member can add here no more. */
    onrefused: () => void;
  } = $props();

  /** Months are read until this many more photos are there, so a small month is not a page of its own. */
  const PAGE = 60;

  const words = addAlbumTexts();
  const texts = photosTexts();

  let months: readonly TimelineBucket[] = $state.raw([]);
  /** How many of `months` have been read. */
  let read = $state(0);
  let items: readonly TimelineAsset[] = $state.raw([]);
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let selection: Selection = $state.raw(empty);
  let active = $state(0);
  let known = $state(false);
  let sending = $state(false);
  let message: string | null = $state(null);
  let retrying = $state(false);
  let refused = $state(false);
  let width = $state(0);
  let box: HTMLElement | undefined = $state();
  const failed = new SvelteSet<string>();
  const keys = createAddKeyHolder();
  let opening = new AbortController();

  const canUpload = uploading();
  let moreArea: HTMLElement | undefined = $state();
  let picker: HTMLInputElement | undefined = $state();

  /** Only now is anything sent: the note on who sees it has been on screen. */
  function upload(): void {
    if (!known || refused || staged.length === 0) return;
    uploads.add(staged, { album: id });
    staged = [];
    // What was chosen from the library still waits for its own button.
    if (selection.ids.size === 0) open = false;
  }

  const activeAsset = $derived(items[active]);
  const geometry = $derived(gridGeometry(width || 960, 192));

  $effect(() => {
    if (!open) return;
    untrack(() => {
      opening = new AbortController();
      selection = empty;
      active = 0;
      message = null;
      retrying = false;
      refused = false;
      keys.reset();
      void load();
    });
    return () => {
      opening.abort();
      staged = [];
      if (untrack(() => refused)) onrefused();
    };
  });

  $effect(() => {
    const node = box;
    if (!node || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      width = node.clientWidth;
    });
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  });

  /** Reads months until there is a page of photos more, or no month is left; false once left. */
  async function readMonths(own: AbortSignal): Promise<boolean> {
    const wanted = items.length + PAGE;
    while (read < months.length && items.length < wanted) {
      const month = months[read];
      if (!month) break;
      const found = await fetchBucketContents(
        api,
        month,
        "timeline",
        null,
        null,
        own,
      );
      if (own.aborted) return false;
      items = [...items, ...(found.value ?? [])];
      read += 1;
    }
    return true;
  }

  async function load(): Promise<void> {
    const own = AbortSignal.any([signal, opening.signal]);
    status = "loading";
    problem = null;
    more = "idle";
    months = [];
    items = [];
    read = 0;
    try {
      const found = await fetchBuckets(api, "timeline", null, null, own);
      if (own.aborted) return;
      months = found.value ?? [];
      if (await readMonths(own)) status = "ready";
    } catch (error) {
      if (own.aborted) return;
      problem = readProblem(error, words.photos.loadFailed);
      status = "error";
    }
  }

  async function showMore(): Promise<void> {
    if (more === "loading") return;
    const own = AbortSignal.any([signal, opening.signal]);
    more = "loading";
    const from = items.length;
    try {
      if (!(await readMonths(own))) return;
      const holdsFocus = moreArea?.contains(focusedElement()) ?? false;
      more = "idle";
      // "Try again" goes; the first photo it brought takes the focus.
      if (holdsFocus) {
        active = Math.min(from, items.length - 1);
        box?.focus({ preventScroll: true });
      }
    } catch {
      if (!own.aborted) more = "error";
    }
  }

  function choose(change: Change): void {
    if (change.refused) {
      message = texts.selection.cap(SELECTION_CAP);
      return;
    }
    selection = change.selection;
    message = null;
    retrying = false;
  }

  const ordered = (): string[] => items.map((item) => item.id);

  function onclick(event: MouseEvent): void {
    const tile = (event.target as Element).closest("[role=option]");
    const index = items.findIndex((item) => tileId(item) === tile?.id);
    const asset = items[index];
    if (!asset) return;
    box?.focus();
    active = index;
    choose(
      event.shiftKey
        ? extend(selection, ordered(), asset.id)
        : toggle(selection, asset.id),
    );
  }

  function onkeydown(event: KeyboardEvent): void {
    const at = items[active];
    if (!at) return;
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      choose(toggle(selection, at.id));
      return;
    }
    const step: Record<string, number> = {
      ArrowRight: active + 1,
      ArrowLeft: active - 1,
      ArrowDown: active + geometry.columns,
      ArrowUp: active - geometry.columns,
      Home: 0,
      End: items.length - 1,
    };
    const next = step[event.key];
    if (next === undefined) return;
    event.preventDefault();
    active = Math.max(0, Math.min(items.length - 1, next));
    const reached = items[active];
    if (!reached) return;
    if (event.shiftKey)
      choose(
        extend(selection, ordered(), reached.id, selection.anchor ?? at.id),
      );
    const node = document.getElementById(tileId(reached));
    // A test document cannot scroll.
    if (node && "scrollIntoView" in node)
      node.scrollIntoView({ block: "nearest" });
  }

  async function add(): Promise<void> {
    const ids = [...selection.ids];
    if (sending || !known || refused || ids.length === 0) return;
    const mine = opening;
    const key = keys.keyFor(id, ids);
    sending = true;
    message = null;
    try {
      const result = await addToAlbum(api, id, ids, key, signal);
      keys.release(key);
      if (mine === opening) open = false;
      onadded(addSummary(result, texts));
    } catch (error) {
      if (!retriesWithSameKey(error)) keys.release(key);
      if (signal.aborted || mine !== opening) return;
      const outcome = addOutcome(error, texts);
      message = outcome.message;
      retrying = outcome.retry === true;
      refused = outcome.refresh === true;
    } finally {
      sending = false;
    }
  }
</script>

<Dialog bind:open fullscreen title={words.photos.title(title)}>
  <div class="add">
    <AudienceNote {api} {signal} {id} bind:ready={known} />
    {#if canUpload()}
      <div class="computer">
        <Button onclick={() => picker?.click()}>
          {words.photos.fromComputer}
        </Button>
        <input
          bind:this={picker}
          type="file"
          multiple
          accept={ACCEPT}
          hidden
          onchange={(event) => {
            staged = [...staged, ...(event.currentTarget.files ?? [])];
            event.currentTarget.value = "";
          }}
        />
        {#if staged.length > 0}
          <Button
            variant="primary"
            disabled={!known || refused}
            onclick={upload}
          >
            {words.photos.upload(staged.length)}
          </Button>
          <Button
            variant="quiet"
            onclick={() => {
              staged = [];
            }}
          >
            {words.photos.clear}
          </Button>
          <ul aria-label={words.photos.files}>
            {#each staged as file, index (index)}
              <li>{file.name}</li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
    <div class="photos">
      {#if status === "loading"}
        <div class="state"><Spinner label={words.photos.loading} /></div>
      {:else if status === "error" && problem}
        <div class="state"><ProblemView {problem} onretry={load} /></div>
      {:else if items.length === 0}
        <div class="state">
          <EmptyState
            icon="photos"
            title={words.photos.none}
            description={words.photos.noneMeaning}
          />
        </div>
      {:else}
        <div
          bind:this={box}
          class="grid"
          role="listbox"
          aria-label={words.photos.grid}
          aria-multiselectable="true"
          aria-activedescendant={activeAsset ? tileId(activeAsset) : undefined}
          tabindex="0"
          style:height="{Math.ceil(items.length / geometry.columns) *
            geometry.rowHeight}px"
          {onclick}
          {onkeydown}
        >
          {#each items as asset, index (asset.id)}
            <PhotoTile
              {asset}
              {api}
              {locale}
              {failed}
              top={Math.floor(index / geometry.columns) * geometry.rowHeight}
              left={((index % geometry.columns) * 100) / geometry.columns}
              width={100 / geometry.columns}
              height={geometry.rowHeight}
              active={index === active}
              picked={selection.ids.has(asset.id)}
              selecting
            />
          {/each}
        </div>
        {#if read < months.length}
          <MorePhotos
            bind:area={moreArea}
            now={more}
            problem={words.photos.moreFailed}
            says
            after={read}
            onmore={showMore}
          />
        {/if}
      {/if}
    </div>
    <div class="bar">
      <p class="meta" role="status">
        {words.photos.selected(selection.ids.size)}
      </p>
      <div role="alert">
        {#if message}<p class="message">
            <Icon name="error" size="sm" />{message}
          </p>{/if}
      </div>
      <Button
        onclick={() => {
          open = false;
        }}
      >
        {words.cancel}
      </Button>
      <Button
        variant="primary"
        disabled={!known || refused || selection.ids.size === 0}
        loading={sending}
        onclick={() => void add()}
      >
        {retrying ? words.retry : words.add}
      </Button>
    </div>
  </div>
</Dialog>

<style>
  /* The dialog's height without its padding and its title: only the photos scroll, so who sees them
     and Add stay on screen. */
  .add {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    block-size: calc(100dvh - var(--space-16) - var(--space-8));
  }
  .computer {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
  }
  .computer ul {
    flex-basis: 100%;
    max-block-size: 6rem;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    overflow-wrap: anywhere;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .photos {
    flex: 1;
    min-block-size: 0;
    overflow-y: auto;
    scrollbar-gutter: stable;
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
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    justify-content: flex-end;
  }
  .meta,
  .message {
    margin: 0;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .meta {
    color: var(--ink-muted);
  }
  .bar > .meta {
    margin-inline-end: auto;
  }
  .message {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--danger);
  }
</style>
