<script lang="ts">
  import {
    type ModuleContext,
    ProblemError,
    fillRoute,
    matchRoute,
  } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    IconButton,
    MenuButton,
    ProblemView,
    Spinner,
    Tooltip,
  } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { toProblem } from "../api.ts";
  import {
    type Entry,
    type Notebook,
    firstNotebook,
    listNotebooks,
    listNotes,
    unchanged,
  } from "./api.ts";
  import { Desk } from "./desk.ts";
  import Folders from "./Folders.svelte";
  import NotePane from "./NotePane.svelte";
  import OpenNote from "./OpenNote.svelte";
  import { Tree, titleOf } from "./tree.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const ROUTES = ["/book/{book}/note/{note}", "/book/{book}"];
  const LOOK_MS = 30_000;
  const desk = new Desk(untrack(() => ctx.api));

  let route = $state(untrack(() => ctx.route));
  const at = $derived(matchRoute(ROUTES, route.path)?.params ?? {});

  let books = $state.raw<readonly Notebook[]>();
  let problem = $state.raw<ProblemError>();
  /** What is in `loaded`, the notebook read last. */
  let tree = $state.raw<Tree>();
  let loaded = $state<string>();
  let etag: string | null = null;
  let lost = $state(false);
  let finding = $state(false);
  let width = $state(0);
  const open = new SvelteSet<string>();

  const first = $derived(books?.[0]);
  const book = $derived(
    books?.find((one) => one.id === at["book"]) ??
      (at["book"] ? undefined : first),
  );
  /** The address names a notebook that is not there, or no longer. */
  const nowhere = $derived(
    books !== undefined && at["book"] !== undefined && !book,
  );
  const current = $derived(loaded === book?.id ? tree : undefined);
  const note = $derived(at["note"]);
  /** The open note, kept while its notebook is read again or was taken away. */
  let entry = $state.raw<Entry>();
  $effect(() => {
    if (!note) entry = undefined;
    else if (current) entry = current.get(note);
    else if (untrack(() => entry?.id) !== note) entry = undefined;
  });
  const rows = $derived(current?.rows(open) ?? []);
  /** Too narrow for the folders and a note beside each other. */
  const narrow = $derived(width > 0 && width < 560);

  $effect(() => {
    ctx.window.setTitle(
      entry && !lost ? titleOf(entry.name) : (book?.name ?? "Notes"),
    );
  });

  // The folders above an opened note open with it.
  $effect(() => {
    if (!note || !current) return;
    for (const folder of current.above(note))
      untrack(() => open.add(folder.id));
  });

  $effect(() => {
    const id = book?.id;
    if (id === undefined || id === untrack(() => loaded)) return;
    tree = undefined;
    lost = false;
    void untrack(() => read(id));
  });

  onMount(() => {
    void start();
    const off = [
      ctx.onRouteChange((next) => {
        route = next;
      }),
      ctx.window.onBeforeClose(leave),
    ];
    let timer: ReturnType<typeof setTimeout> | undefined;
    const later = (): void => {
      timer = setTimeout(again, LOOK_MS);
    };
    const again = (): void => {
      void look();
      later();
    };
    // Each look walks the whole notebook on the server, so none is made for a page nobody sees.
    const shown = (): void => {
      clearTimeout(timer);
      if (!document.hidden) again();
    };
    later();
    const unload = (event: BeforeUnloadEvent): void => {
      if (desk.waiting) event.preventDefault();
    };
    document.addEventListener("visibilitychange", shown);
    window.addEventListener("beforeunload", unload);
    return () => {
      for (const stop of off) stop();
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", shown);
      window.removeEventListener("beforeunload", unload);
    };
  });

  /** Reads the notebooks, and asks for the first one when the person has none of their own. */
  async function start(): Promise<void> {
    problem = undefined;
    try {
      let found = await listNotebooks(ctx.api, ctx.signal);
      if (!found.some((one) => one.own)) {
        try {
          found = [await firstNotebook(ctx.api, ctx.signal), ...found];
        } catch (error) {
          // Shared notebooks stay useful to somebody who may not make one.
          if (!found.length) throw error;
        }
      }
      books = found;
    } catch (error) {
      if (!ctx.signal.aborted) problem = toProblem(error);
    }
  }

  const refused = (error: unknown): boolean =>
    error instanceof ProblemError &&
    (error.status === 403 || error.status === 404);

  async function read(id: string): Promise<void> {
    problem = undefined;
    try {
      const list = await listNotes(ctx.api, id, ctx.signal);
      if (book?.id !== id) return;
      tree = new Tree(id, list.entries);
      etag = list.etag;
      loaded = id;
    } catch (error) {
      if (ctx.signal.aborted || book?.id !== id) return;
      if (refused(error)) await close();
      else if (!tree) problem = toProblem(error);
    }
  }

  /** The notebook is gone: nothing of it stays, besides text the person typed. */
  async function close(): Promise<void> {
    lost = true;
    tree = undefined;
    loaded = undefined;
    etag = null;
    finding = false;
    open.clear();
    const id = book?.id;
    const found = await listNotebooks(ctx.api, ctx.signal).catch(
      () => undefined,
    );
    books = (found ?? books ?? []).filter((one) => one.id !== id);
  }

  let looking = false;
  async function look(): Promise<void> {
    const id = loaded;
    if (looking || document.hidden || id === undefined || etag === null) return;
    looking = true;
    try {
      if (!(await unchanged(ctx.api, id, etag, ctx.signal)) && loaded === id)
        await read(id);
    } catch {
      // The next look tries again.
    } finally {
      looking = false;
    }
  }

  function saved(copy: string | undefined): void {
    const id = loaded;
    if (id === undefined) return;
    void read(id).then(() => {
      if (copy && at["book"] === id) show(copy);
    });
  }

  function show(id: string): void {
    if (book)
      ctx.navigate(fillRoute(ROUTES[0] ?? "", { book: book.id, note: id }));
  }

  function choose(id: string): void {
    ctx.navigate(fillRoute(ROUTES[1] ?? "", { book: id }));
  }

  let warned = false;
  /** A window closes once everything typed is saved, or when asked a second time. */
  async function leave(): Promise<boolean> {
    entryGone = true;
    await tick();
    const kept = await desk.saveAll();
    entryGone = false;
    if (kept || warned) return true;
    warned = true;
    ctx.toast(
      "A note could not be saved. Close the window again to leave without it.",
      {
        kind: "error",
      },
    );
    return false;
  }
  /** Takes the pane away for a moment, which saves what is in it. */
  let entryGone = $state(false);

  function onkeydown(event: KeyboardEvent): void {
    if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey)
      return;
    if (event.key.toLowerCase() !== "o" || !current || !ctx.window.focused)
      return;
    event.preventDefault();
    finding = true;
  }
</script>

<svelte:document {onkeydown} />

{#snippet people()}
  {#if book}
    <p class="people">
      {book.shared
        ? book.own
          ? "Others can see this notebook too"
          : "Shared with you"
        : "Only you can see this notebook"}
    </p>
  {/if}
{/snippet}

<div class="notes" class:narrow bind:clientWidth={width}>
  {#if problem && !books}
    <ProblemView {problem} onretry={() => void start()} />
  {:else if !books}
    <div class="center"><Spinner label="Opening Notes" /></div>
  {:else}
    {#if !narrow || !note}
      <nav aria-label="Notebook">
        <header>
          {#if books.length > 1}
            <MenuButton
              variant="quiet"
              label={book?.name ?? "Notebooks"}
              items={books.map((one) => ({
                id: one.id,
                label: one.name,
                icon:
                  one.id === book?.id
                    ? "check"
                    : one.shared
                      ? "household"
                      : "lock",
                onselect: () => {
                  choose(one.id);
                },
              }))}
            />
          {:else}
            <h1>{book?.name ?? "Notes"}</h1>
          {/if}
          <Tooltip text="Open a note by its name (Ctrl or Cmd + O)">
            {#snippet trigger(attributes)}
              <IconButton
                {...attributes}
                label="Open a note"
                icon="search"
                disabled={!current}
                onclick={() => {
                  finding = true;
                }}
              />
            {/snippet}
          </Tooltip>
        </header>
        {@render people()}
        {#if problem}
          <ProblemView {problem} onretry={() => void (book && read(book.id))} />
        {:else if nowhere || lost}
          <EmptyState icon="lock" title="You can't open this notebook">
            {#snippet actions()}
              {#if first}
                <Button
                  onclick={() => {
                    lost = false;
                    choose(first.id);
                  }}
                >
                  Open {first.name}
                </Button>
              {/if}
            {/snippet}
          </EmptyState>
        {:else if !current}
          <div class="center"><Spinner label="Opening notebook" /></div>
        {:else if current.empty}
          <p class="empty">
            No notes here yet. Markdown files you put in this folder in Files
            show here.
          </p>
        {:else}
          <div class="folders">
            <Folders
              label="Notes in {book?.name ?? ''}"
              {rows}
              current={note}
              onopen={show}
              ontoggle={(id: string, opened: boolean) => {
                if (opened) open.add(id);
                else open.delete(id);
              }}
            />
          </div>
        {/if}
      </nav>
    {/if}
    {#if !narrow || note}
      <main>
        {#if entry && !entryGone}
          {#key entry.id}
            <NotePane
              {ctx}
              {desk}
              {entry}
              {lost}
              canEdit={book?.can_edit ?? false}
              onsaved={saved}
              onback={narrow && book
                ? () => {
                    choose(book.id);
                  }
                : undefined}
            />
          {/key}
        {:else if note && current}
          <EmptyState
            icon="file-text"
            title="This note is not here"
            description="It may have been moved, renamed or deleted."
          >
            {#snippet actions()}
              {#if narrow && book}
                <Button
                  onclick={() => {
                    choose(book.id);
                  }}
                >
                  Back to the notes
                </Button>
              {/if}
            {/snippet}
          </EmptyState>
        {:else if note && !nowhere && !lost}
          <div class="center"><Spinner label="Opening note" /></div>
        {:else if current && !current.empty}
          <EmptyState icon="file-text" title="Choose a note" />
        {/if}
      </main>
    {/if}
  {/if}
</div>

{#if finding && current}
  <OpenNote bind:open={finding} tree={current} onopen={show} />
{/if}

<style>
  .notes {
    display: grid;
    grid-template: minmax(0, 1fr) / clamp(13rem, 28%, 20rem) minmax(0, 1fr);
    block-size: 100%;
    background: var(--surface);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .notes.narrow,
  .notes:has(> .center) {
    grid-template-columns: minmax(0, 1fr);
  }
  nav {
    display: flex;
    flex-direction: column;
    min-block-size: 0;
    min-inline-size: 0;
    border-inline-end: 1px solid var(--line);
    background: var(--surface-sunken);
  }
  .narrow nav {
    border: 0;
  }
  nav header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-block-size: var(--control-lg);
    padding: var(--space-2) var(--space-2) 0 var(--space-4);
  }
  /* A quiet button has room of its own before its words. */
  nav header:not(:has(h1)) {
    padding-inline-start: 0;
  }
  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .people,
  .empty {
    margin: 0;
    padding: 0 var(--space-4) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .folders {
    flex: 1;
    min-block-size: 0;
  }
  main {
    min-block-size: 0;
    min-inline-size: 0;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
  }
  main > :global(section) {
    place-self: center;
  }
  .center {
    display: grid;
    place-items: center;
    block-size: 100%;
  }
</style>
