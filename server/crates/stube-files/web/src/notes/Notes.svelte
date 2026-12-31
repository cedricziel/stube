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
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onMount, tick, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { newKey, toProblem, trashNode } from "../api.ts";
  import {
    type Entry,
    type Notebook,
    firstNotebook,
    listNotebooks,
    listNotes,
    unchanged,
  } from "./api.ts";
  import { inTime } from "../leave.ts";
  import { uploads } from "../upload.ts";
  import type { PathLink } from "../address.ts";
  import { fileAt, unopened } from "../file-at.ts";
  import type { NoteLink } from "../note-marks.ts";
  import Books from "./Books.svelte";
  import Deleted from "./Deleted.svelte";
  import Move from "./Move.svelte";
  import type { MovedNote } from "./moved.ts";
  import MovedBack from "./MovedBack.svelte";
  import { Desk, type Draft } from "./desk.ts";
  import { Shelf } from "./shelf.ts";
  import Folders from "./Folders.svelte";
  import NotePane from "./NotePane.svelte";
  import Rescue from "./Rescue.svelte";
  import Tags from "./Tags.svelte";
  import { DAILY, dayOf } from "./names.ts";
  import { Tree, titleOf } from "./tree.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const ROUTES = ["/book/{book}/note/{note}", "/book/{book}"];
  const LOOK_MS = 30_000;
  /** This browser keeps text that is not saved. */
  let keeps = $state(true);
  const desk = untrack(
    () =>
      new Desk(
        ctx.api,
        new Shelf(ctx, (now) => {
          keeps = now;
        }),
      ),
  );
  // The queue goes on once the window closes, as for Files.
  untrack(() => {
    uploads.attach({
      api: ctx.api,
      progress: (taskId, state) => {
        ctx.progress(taskId, state);
      },
    });
  });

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
  let OpenNote = $state.raw<typeof import("./OpenNote.svelte").default>();
  /** The tag whose notes are listed in place of the folders. */
  let tag = $state<string>();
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
  /** Where the note opens, new with each address. */
  const spot = $derived({ heading: route.query.get("at") ?? undefined });
  /** The open note, kept while its notebook is read again or was taken away. */
  let entry = $state.raw<Entry>();
  /** Notes just written here, until the list has them. */
  const made = new SvelteMap<string, Entry>();
  $effect(() => {
    if (!note) entry = undefined;
    else if (current) entry = current.get(note) ?? made.get(note);
    else if (untrack(() => entry?.id) !== note) entry = undefined;
  });
  /** Names the pane of a new note, which stays the pane of that note once it has a file. */
  let fresh = $state<string>();
  /** What it begins with, and where it was started. It stays there, whatever the window shows. */
  let begun = $state.raw<{
    readonly text?: string;
    readonly book: string;
    readonly folder: string;
    readonly name?: string;
    readonly within?: string;
  }>();
  let count = 0;
  const panes = new SvelteMap<string, string>();
  const pane = $derived(fresh ?? (note && (panes.get(note) ?? note)));
  /** A note whose text another one took over: opened again, it needs a pane of its own. */
  let left: string | undefined;
  /** The notebook of the open note. */
  const home = $derived(
    fresh && begun ? books?.find((one) => one.id === begun?.book) : book,
  );
  const whoOf = (one: Notebook | undefined): string =>
    !one?.shared
      ? "Only you can see this notebook"
      : one.own
        ? "Others can see this notebook too"
        : "Shared with you";
  /** A text that could not be saved, and whose notebook is gone. */
  const astray = $derived(books && desk.astray(books));
  /** A text from the device whose note is gone, and whether the person looks at it. */
  const gone = $derived(desk.gone);
  let rescuing = $state(false);
  /** The person has the text elsewhere, so it leaves the device. */
  function rescued(id: string, saved?: { readonly book: string; readonly note: string }): void {
    rescuing = false;
    desk.drop(id);
    if (!saved) return;
    fresh = undefined;
    ctx.navigate(fillRoute(ROUTES[0] ?? "", saved));
    if (loaded === saved.book) void read(saved.book);
  }
  const rows = $derived(current?.rows(open) ?? []);
  /** Too narrow for the folders and a note beside each other. */
  const narrow = $derived(width > 0 && width < 560);

  $effect(() => {
    ctx.window.setTitle(
      lost
        ? "Notes"
        : fresh
          ? "New note"
          : entry
            ? titleOf(entry.name)
            : (book?.name ?? "Notes"),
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
    tag = undefined;
    lost = false;
    void untrack(() => read(id));
  });

  onMount(() => {
    void start();
    const off = [
      ctx.onRouteChange((next) => {
        route = next;
        fresh = undefined;
        if (left !== undefined) panes.set(left, newPane());
        left = undefined;
      }),
      ctx.window.onBeforeClose(() => inTime(ctx, leave())),
    ];
    let timer: ReturnType<typeof setTimeout> | undefined;
    const later = (): void => {
      timer = setTimeout(again, LOOK_MS);
    };
    const again = (): void => {
      void look();
      void resume();
      later();
    };
    // Each look walks the whole notebook on the server, so none is made for a page nobody sees.
    const shown = (): void => {
      clearTimeout(timer);
      if (!document.hidden) again();
    };
    later();
    const online = (): void => void resume();
    online();
    const unload = (event: BeforeUnloadEvent): void => {
      if (desk.waiting || desk.adding) event.preventDefault();
    };
    document.addEventListener("visibilitychange", shown);
    window.addEventListener("beforeunload", unload);
    window.addEventListener("online", online);
    return () => {
      for (const stop of off) stop();
      window.removeEventListener("online", online);
      void desk.close();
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

  /** A save reached the server; `other` is a further note that came of it. */
  function saved(other?: Entry): void {
    const id = loaded;
    if (id === undefined) return;
    const into = fresh !== undefined ? begun?.book : id;
    if (other && pane !== undefined && into !== undefined) {
      made.set(other.id, other);
      // The pane goes on with the other note, so nothing typed in it is lost.
      panes.set(other.id, pane);
      if (fresh === undefined) left = note;
      entry = other;
      ctx.navigate(fillRoute(ROUTES[0] ?? "", { book: into, note: other.id }));
    }
    void read(id).then(() => {
      if (other && into === id) made.delete(other.id);
    });
  }

  /** Saves the texts an earlier page left on this device. */
  const resume = (): Promise<void> =>
    desk.resume(({ name }, { written, message }) => {
      const title = titleOf(name);
      if (!written) ctx.toast(`${title}: ${message}`, { kind: "error" });
      else if (written.copy)
        ctx.toast(`Someone else changed ${title} meanwhile. Their text is kept, and yours is in ${titleOf(written.name)}.`);
      else ctx.toast(`Your unsaved text in ${title} is saved now.`);
      if (written) saved();
    });

  /** The note deleted last, until it is back or the person closes the line about it. */
  let deleted = $state.raw<{ readonly note: Entry; readonly book: string }>();
  /** One key for each time a note is deleted, also when the answer was lost and it is sent again. */
  let sent = { id: "", key: "" };
  async function remove(one: Entry): Promise<void> {
    const from = loaded;
    if (from === undefined) return;
    if (sent.id !== one.id) sent = { id: one.id, key: newKey() };
    try {
      await trashNode(ctx.api, one.id, ctx.signal, sent.key);
      moved = undefined;
      deleted = { note: one, book: from };
    } catch (error) {
      if (ctx.signal.aborted) return;
      const found = toProblem(error);
      const title = titleOf(one.name);
      // Somebody else was faster, or the person has no access any more.
      if (found.status !== 404) {
        // A refusal is kept for its key, and would be given again.
        if (found.status < 500) sent = { id: "", key: "" };
        ctx.toast(`${title} was not deleted. ${found.detail ?? found.title}`, {
          kind: "error",
        });
        return;
      }
      ctx.toast(`${title} is not here any more.`);
    }
    sent = { id: "", key: "" };
    made.delete(one.id);
    if (note === one.id) choose(from);
    await read(from);
  }

  async function back(here: boolean): Promise<void> {
    const one = deleted;
    deleted = undefined;
    if (!one) return;
    if (loaded === one.book) await read(one.book);
    if (!here) return;
    fresh = undefined;
    ctx.navigate(
      fillRoute(ROUTES[0] ?? "", { book: one.book, note: one.note.id }),
    );
  }

  /** The note the person chooses a folder for. */
  let moving = $state.raw<Entry>();
  let asking = $state(false);
  /** The note moved last, until it is back or the person closes the line about it. */
  let moved = $state.raw<MovedNote>();
  function placed(one: MovedNote): void {
    deleted = undefined;
    moved = one;
    if (loaded === one.book) void read(one.book);
  }

  let page: { settle: () => Promise<boolean> } | undefined = $state();
  /** Saves all that was typed, on the page and in notes left before. */
  async function settle(): Promise<boolean> {
    const here = (await page?.settle()) ?? true;
    return (await desk.saveAll()) && here;
  }

  const newPane = (): string => `new:${String((count += 1))}`;

  function show(id: string, heading?: string): void {
    fresh = undefined;
    if (!book) return;
    const path = fillRoute(ROUTES[0] ?? "", { book: book.id, note: id });
    ctx.navigate(heading ? `${path}?at=${encodeURIComponent(heading)}` : path);
  }

  function choose(id: string): void {
    fresh = undefined;
    ctx.navigate(fillRoute(ROUTES[1] ?? "", { book: id }));
  }

  function follow(link: NoteLink | PathLink, from: string): void {
    if ("path" in link) {
      void followPath(link, from).catch((error: unknown) => {
        if (!ctx.signal.aborted) ctx.toast(toProblem(error).title, { kind: "error" });
      });
      return;
    }
    const { name, heading } = link;
    if (!current) return;
    const found = current.resolve(name, from);
    if (found) {
      show(found.id, heading);
      return;
    }
    const title = name.split("/").at(-1)?.trim() ?? name;
    if (!book?.can_edit) {
      // The same words for a note that is missing and for one the person may not see.
      ctx.toast(`There is no note called ${title} here.`);
      return;
    }
    // The list leaves such a note out, so the link would never lead to it.
    if (name.split("/").some((part) => part.trim().startsWith("."))) {
      ctx.toast(
        "Names that begin with a dot stay hidden. Change the link to start this note.",
      );
      return;
    }
    begun = {
      book: book.id,
      text: `# ${titleOf(title)}\n\n`,
      // The name in the link, whatever the first line says by then.
      name: `${titleOf(title)}.md`,
      ...current.placeFor(name),
    };
    fresh = newPane();
  }

  /** An ordinary link: to a note, or to another file of the notebook, which opens in Files. */
  async function followPath(link: PathLink, from: string): Promise<void> {
    if (!current || !book) return;
    const [here, tree] = [route.path, current];
    const above = [from, ...tree.above(from).map(({ id }) => id), ...(from === book.id ? [] : [book.id])];
    // `/` starts at another place than the notebook.
    const known = link.path.startsWith("/") ? undefined : tree.at(link.path, from);
    const found = known ?? (await fileAt(ctx.api, link.path, above, ctx.signal));
    if (route.path !== here) return;
    if (typeof found !== "object") ctx.toast(unopened(link, found, "notebook"));
    else if (tree.get(found.id)) show(found.id, link.heading);
    // What was typed is saved first. The page says it when that fails.
    else if ((await settle()) && route.path === here) void ctx.openModule("files", `/file/${found.id}`);
  }

  /** The note for today, or a new one that is made when something is written in it. */
  function today(): void {
    if (!current || !book) return;
    const day = dayOf(new Date());
    const found = current.resolve(`${DAILY}/${day}`, book.id);
    if (found && current.above(found.id).length === 1) show(found.id);
    else if (!book.can_edit) ctx.toast("There is no note for today yet.");
    else if (fresh === undefined || begun?.name !== `${day}.md`) {
      begun = {
        book: book.id,
        folder: book.id,
        name: `${day}.md`,
        within: DAILY,
      };
      fresh = newPane();
    }
  }

  /** An empty note at once, or the one of this notebook that could not be saved. */
  function write(): void {
    if (fresh !== undefined || loaded === undefined) return;
    begun = { book: loaded, folder: loaded };
    fresh = desk.unsaved(loaded) ?? newPane();
  }

  /** Shows a text whose notebook is gone, so that the person can keep it elsewhere. */
  function rescue([id, { book, parent }]: [string, Draft]): void {
    begun = { book, folder: parent ?? "" };
    fresh = id;
  }

  function added(one: Notebook): void {
    books = [...(books ?? []).filter(({ id }) => id !== one.id), one];
    choose(one.id);
    void refresh();
  }

  async function removed(one: Notebook): Promise<void> {
    // A new note is saved in the folder, which stays.
    fresh = undefined;
    books = (books ?? []).filter(({ id }) => id !== one.id);
    if (loaded === one.id) {
      tree = undefined;
      loaded = undefined;
      etag = null;
    }
    ctx.navigate("/");
    // The last one of the person's own gone: Notes starts again, as on the first visit.
    if (books.length) await refresh();
    else await start();
  }

  async function refresh(): Promise<void> {
    books =
      (await listNotebooks(ctx.api, ctx.signal).catch(() => undefined)) ??
      books;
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

  /** Loads the box behind the magnifying glass, which the start leaves out. */
  async function ready(): Promise<void> {
    OpenNote ??= (await import("./OpenNote.svelte")).default;
  }
  // Early, so that the first letters typed after the keys are not lost.
  $effect(() => {
    if (current) void ready().catch(() => undefined);
  });

  function find(): void {
    finding = true;
    ready().catch(() => {
      finding = false;
      if (!ctx.signal.aborted)
        ctx.toast("The search could not be loaded. Try again.", {
          kind: "error",
        });
    });
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey)
      return;
    if (event.key.toLowerCase() !== "o" || !current || !ctx.window.focused)
      return;
    event.preventDefault();
    find();
  }
</script>

<svelte:document {onkeydown} />

{#if gone && books}
  {#key gone[0]}
    <Rescue
      {ctx}
      draft={gone[1]}
      books={books.filter((one) => one.can_edit)}
      bind:open={rescuing}
      ondone={(saved?: { readonly book: string; readonly note: string }) => {
        rescued(gone[0], saved);
      }}
    />
  {/key}
{/if}

<div class="notes" class:narrow bind:clientWidth={width}>
  {#if problem && !books}
    <ProblemView {problem} onretry={() => void start()} />
  {:else if !books}
    <div class="center"><Spinner label="Opening Notes" /></div>
  {:else}
    {#if !narrow || !pane}
      <nav aria-label="Notebook">
        <header>
          <Books
            {ctx}
            {books}
            {book}
            onchoose={choose}
            onadded={added}
            onremoved={(one: Notebook) => void removed(one)}
            onclosed={() => void refresh()}
          />
          <span class="tools">
            <IconButton
              tip="Open a note by its name or text (Ctrl or Cmd + O)"
              label="Open a note"
              icon="search"
              disabled={!current}
              onclick={find}
            />
            <IconButton
              tip="The note for today"
              label="Today"
              icon="calendar"
              disabled={!current}
              onclick={today}
            />
            {#if book?.can_edit}
              <IconButton
                label="New note"
                icon="plus"
                disabled={!current}
                onclick={write}
              />
            {/if}
          </span>
        </header>
        {#if book}<p class="people">{whoOf(book)}</p>{/if}
        {#if astray && astray[0] !== pane}
          <div class="astray" role="alert">
            <p>A text is not saved, and its notebook is gone.</p>
            <Button
              size="sm"
              onclick={() => {
                rescue(astray);
              }}
            >
              Show the text
            </Button>
          </div>
        {/if}
        {#if gone}
          <div class="astray" role="alert">
            <p>You can't open the note {titleOf(gone[1].name)} any more. Your unsaved text is still here.</p>
            <Button size="sm" onclick={() => (rescuing = true)}>Show my text</Button>
          </div>
        {/if}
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
            show here too.
          </p>
        {:else}
          {#if tag === undefined}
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
          {#key loaded}
            <Tags
              api={ctx.api}
              book={loaded ?? ""}
              tree={current}
              current={note}
              onopen={show}
              bind:tag
            />
          {/key}
        {/if}
      </nav>
    {/if}
    {#if !narrow || pane}
      <main>
        {#if pane && (fresh !== undefined || entry !== undefined) && !entryGone}
          {#key pane}
            <NotePane
              bind:this={page}
              {ctx}
              {desk}
              id={pane}
              entry={fresh ? undefined : entry}
              book={(fresh && begun?.book) ?? loaded ?? ""}
              folder={(fresh && begun?.folder) ?? loaded ?? ""}
              tree={current}
              start={begun?.text}
              name={begun?.name}
              within={begun?.within}
              {spot}
              onfollow={follow}
              ontag={(one: string) => {
                tag = one;
                if (narrow && book) choose(book.id);
              }}
              onopen={show}
              who={whoOf(home)}
              shared={home?.shared ?? false}
              {keeps}
              lost={lost || !home}
              canEdit={home?.can_edit ?? false}
              onsaved={saved}
              onmove={(one: Entry) => {
                moving = one;
                asking = true;
              }}
              ondelete={remove}
              onclose={() => {
                fresh = undefined;
              }}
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
        {:else if current}
          <EmptyState
            icon="file-text"
            title={current.empty ? "Write your first note" : "Choose a note"}
          >
            {#snippet actions()}
              {#if current.empty && book?.can_edit}
                <Button variant="primary" onclick={write}>Start writing</Button>
              {/if}
            {/snippet}
          </EmptyState>
        {/if}
      </main>
    {/if}
    {#if deleted}
      {#key deleted}
        <Deleted
          {ctx}
          note={deleted.note}
          onback={(here: boolean) => void back(here)}
          onclose={() => {
            deleted = undefined;
          }}
        />
      {/key}
    {/if}
    {#if moved}
      {#key moved}
        <MovedBack
          {ctx}
          {settle}
          {moved}
          onback={() => {
            const book = moved?.book;
            moved = undefined;
            if (book !== undefined && loaded === book) void read(book);
          }}
          onclose={() => {
            moved = undefined;
          }}
        />
      {/key}
    {/if}
  {/if}
</div>

{#if moving && current && book}
  {#key moving}
    <Move
      {ctx}
      note={moving}
      {book}
      tree={current}
      bind:open={asking}
      onmoved={placed}
    />
  {/key}
{/if}

{#if OpenNote && finding && current && book}
  <OpenNote
    bind:open={finding}
    api={ctx.api}
    book={book.id}
    tree={current}
    onopen={show}
  />
{/if}

<style>
  .notes {
    display: grid;
    grid-template: minmax(0, 1fr) auto / clamp(13rem, 28%, 20rem) minmax(
        0,
        1fr
      );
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
    /* The menu has room of its own before its words. */
    padding: var(--space-2) var(--space-2) 0 0;
  }
  .tools {
    display: flex;
    flex: none;
  }
  .people,
  .empty {
    margin: 0;
    padding: 0 var(--space-4) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .astray {
    display: grid;
    justify-items: start;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-block: 1px solid var(--line);
  }
  .astray p {
    margin: 0;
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
