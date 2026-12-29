<script module lang="ts">
  /** The links whose heading was gone to. A pane made again for the same one does not go again. */
  const arrived = new WeakSet();
</script>

<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { fileContentUrl, toProblem } from "../api.ts";
  import { goToHeading } from "../note-heading.ts";
  import { readNote as parse } from "../note-read.ts";
  import { type Base, readNote, saveCopy } from "../note-save.ts";
  import { Ticks, exact } from "../note-tick.ts";
  import { type NotePart, holdsPicture } from "../note-parts.ts";
  import NoteView from "../NoteView.svelte";
  import { type Entry, listNotes } from "./api.ts";
  import type { NoteLink } from "../note-marks.ts";
  import type { Desk } from "./desk.ts";
  import Editor from "./Editor.svelte";
  import LinkedFrom from "./LinkedFrom.svelte";
  import { nameOf } from "./names.ts";
  import Rename from "./Rename.svelte";
  import { Tree, titleOf } from "./tree.ts";

  /** One note, read or edited in its place. The window gives each note a pane of its own. */
  let {
    ctx,
    desk,
    id,
    entry,
    book,
    folder,
    who,
    shared,
    canEdit,
    lost,
    tree,
    start = "",
    name,
    within,
    spot,
    onfollow,
    ontag,
    onback,
    onopen,
    onsaved,
    onclose,
  }: {
    ctx: ModuleContext;
    desk: Desk;
    /** Names the text in the desk. */
    id: string;
    /** Unset for a new note until its first save. */
    entry: Entry | undefined;
    /** Where a new note goes, and who can see it there. */
    folder: string;
    /** The notebook it was opened or started in. */
    book: string;
    who: string;
    /** Others can open the notebook too. */
    shared: boolean;
    canEdit: boolean;
    /** The person may no longer open the notebook. */
    lost: boolean;
    /** The notebook, for the links of the note and the names offered while typing. */
    tree: Tree | undefined;
    /** What a new note begins with; it is not saved until something is added. */
    start?: string | undefined;
    /** The name of a new note; its first line gives it without one. */
    name?: string | undefined;
    /** The path of a folder in `folder` a new note goes into. */
    within?: string | undefined;
    /** Where a note opens: a new object for each time a link was followed. */
    spot: { readonly heading: string | undefined };
    /** Opens the note that a link names, or starts it. */
    onfollow: (link: NoteLink, from: string) => void;
    /** Set where the note takes the place of the folders. */
    onback?: (() => void) | undefined;
    onopen: (id: string) => void;
    /** Lists the notes with a tag. */
    ontag: (tag: string) => void;
    /**
     * A save reached the server. `note` is another note that has the text now: a separate file,
     * or the file of a new note, whose pane stays.
     */
    onsaved: (note?: Entry) => void;
    /** The person gave a new note up. */
    onclose: () => void;
  } = $props();

  let phase = $state<"loading" | "ready" | "large" | "binary" | "failed">(
    "loading",
  );
  let problem = $state.raw<ProblemError>();
  let base = $state.raw<Base>();
  let text = $state("");
  // A textarea hands back LF only; a note written with CRLF keeps it.
  let crlf = $state(false);
  let parts = $state.raw<readonly NotePart[] | null>();
  /** The checkboxes of the text shown. */
  let ticks = $state.raw<Ticks>();
  let editing = $state(false);
  let saving = $state(false);
  let failure = $state("");
  /** The person can add no file beside this note, so their text can only go to their Home. */
  let alone = $state(false);
  let said = $state("");
  let area: { focus: (caret: number) => void } | undefined = $state();
  let page: HTMLElement | undefined = $state();
  let gone = false;
  // The window may show another notebook by the time a text is saved. It must not go there.
  let origin = untrack(() => ({ book, folder, within }));
  /** The file name of a new note, or of a text whose note is not open here any more. */
  let named = $state(untrack(() => name));
  let renaming = $state(false);

  const typed = $derived(crlf ? text.replace(/\r?\n/g, "\r\n") : text);
  /** No file has the text yet. */
  const fresh = $derived(entry === undefined && base === undefined);
  const changed = $derived(
    fresh
      ? typed.trim() !== start.trim()
      : base !== undefined && typed !== base.text,
  );
  const title = $derived(
    entry ? titleOf(entry.name) : named ? titleOf(named) : "New note",
  );

  /** The folder the note is in, which its links start from. */
  const place = $derived(entry?.parent ?? folder);

  // Once for each link: a later change of the text leaves the person where they are.
  $effect(() => {
    if (phase !== "ready" || arrived.has(spot)) return;
    if (!editing && parts === undefined) return;
    arrived.add(spot);
    if (editing) return;
    void tick().then(() => {
      goToHeading(page, spot.heading);
    });
  });

  /** The pictures of the notebook, read when the note shows one. */
  let pictures = $state.raw<Tree>();
  $effect(() => {
    if (!tree || !parts || !holdsPicture(parts)) return;
    void listNotes(ctx.api, book, ctx.signal, { show: "pictures" }).then(
      ({ entries }) => {
        pictures = new Tree(book, entries);
      },
      // The note shows the name of a picture that is not there, so it does here.
      () => undefined,
    );
  });
  function pictureAt(
    what: { readonly name: string } | { readonly path: string },
  ): string | undefined {
    const found =
      "name" in what
        ? pictures?.resolve(what.name, place)
        : pictures?.at(what.path, place);
    return found && fileContentUrl(ctx.api, found.id, true);
  }

  onMount(() => {
    void open();
    const hidden = (): void => {
      if (!document.hidden) return;
      void ticks?.flush();
      void keep();
    };
    // A phone may end a page it hid, and nothing runs after that.
    document.addEventListener("visibilitychange", hidden);
    const unload = (event: BeforeUnloadEvent): void => {
      if (changed) event.preventDefault();
    };
    window.addEventListener("beforeunload", unload);
    return () => {
      document.removeEventListener("visibilitychange", hidden);
      window.removeEventListener("beforeunload", unload);
    };
  });
  onDestroy(() => {
    gone = true;
    void ticks?.flush();
    void keep();
  });

  // Somebody else's change shows by itself, unless there is text of one's own to keep.
  let seen: string | undefined;
  $effect(() => {
    // A tick is saved over the version that was read, and finds such a change itself.
    if (ticks?.waiting) return;
    const now = entry?.modified_at;
    if (seen !== undefined && seen !== now && !changed && !saving) void load();
    seen = now;
  });

  async function open(): Promise<void> {
    const left = await desk.left(id);
    if (gone) return;
    if (!left) {
      if (entry) {
        await load();
        return;
      }
      phase = "ready";
      text = start;
      await edit();
      return;
    }
    crlf = left.text.includes("\r\n");
    text = left.text;
    base = left.base;
    origin = { book: left.book, folder: left.parent, within: left.within };
    if (base || left.name !== nameOf(left.text)) named = left.name;
    phase = "ready";
    editing = true;
    failure = "This text is not saved yet.";
  }

  async function load(): Promise<void> {
    if (!entry) return;
    try {
      const found = await readNote(ctx.api, entry.id, ctx.signal);
      if (gone || changed) return;
      problem = undefined;
      if (!found) {
        phase = "large";
        return;
      }
      if (phase === "ready" && found.etag !== null && found.etag === base?.etag)
        return;
      const read = exact(found.bytes);
      if (read === undefined) {
        phase = "binary";
        return;
      }
      crlf = read.includes("\r\n");
      text = read;
      base = found.etag
        ? { file: entry.id, etag: found.etag, text: read }
        : undefined;
      await format(read);
      phase = "ready";
    } catch (error) {
      if (gone || ctx.signal.aborted) return;
      problem = toProblem(error);
      phase = "failed";
    }
  }

  async function format(source: string): Promise<void> {
    const next = await parse(source, ctx.signal);
    if (source !== typed) return;
    parts = next;
    ticks = undefined;
    if (!entry || !next || base?.text !== source) return;
    ticks = new Ticks(ctx.api, title, { ...base, text: source }, next, {
      show: (now, other) => {
        base = now;
        text = now.text;
        crlf = now.text.includes("\r\n");
        if (other !== undefined) parts = other;
        if (!gone) onsaved();
      },
      say: (words) => {
        ctx.toast(words, { kind: "error" });
      },
    });
    desk.follow(id, ticks);
  }

  /** Puts what was typed into the file. True when nothing is left to save. */
  async function keep(always = false): Promise<boolean> {
    if (!changed && !always) return true;
    const sent = typed;
    const from = entry;
    const away = lost;
    saving = true;
    failure = said = "";
    const report = await desk.save(id, {
      base,
      book: origin.book,
      parent: from?.parent ?? origin.folder,
      ...(!from && { within: origin.within }),
      name: from?.name ?? named ?? nameOf(sent),
      text: sent,
    });
    saving = false;
    const { written } = report;
    alone = report.alone === true;
    if (!written) {
      failure = alone
        ? from
          ? `Someone else changed ${title} meanwhile, and you can't add notes to this folder. Your text is still here.`
          : "You can't add notes to this notebook any more. Your text is still here."
        : report.message;
      if (gone)
        ctx.toast(
          from
            ? `${title}: ${failure}`
            : `${failure}${away ? "" : " New note opens it again."}`,
          {
            kind: "error",
          },
        );
      return false;
    }
    const other: Entry | undefined = written.copy
      ? {
          id: written.copy,
          parent: written.parent ?? origin.folder,
          kind: "file",
          name: written.name,
          modified_at: "",
        }
      : undefined;
    if (from && other) {
      ctx.toast(
        `Someone else changed ${title} meanwhile. Their text is kept, and yours is in ${titleOf(written.name)}.`,
      );
    }
    if (from && other && !written.base && typed !== sent) {
      // Nothing can go into the other note without its version. The next save keeps this apart too.
      failure = "What you typed last is not saved yet.";
      onsaved();
      return false;
    }
    // After somebody else's change, this pane goes on with the separate note.
    base =
      written.base ?? (other ? undefined : base && { ...base, text: sent });
    said = "Saved";
    if (other && !written.base) {
      // The file is there, but not its version. Reading it finds that, unless more was typed.
      if (typed !== sent) {
        onsaved();
        return false;
      }
      phase = "loading";
      editing = false;
      onsaved(other);
      await tick();
      await load();
      return true;
    }
    // Somebody who left does not want to be taken back.
    onsaved(gone ? undefined : other);
    return true;
  }

  async function edit(): Promise<void> {
    if (ticks?.waiting) {
      saving = true;
      await ticks.flush();
      saving = false;
      if (gone) return;
    }
    editing = true;
    await tick();
    area?.focus(fresh ? text.length : 0);
  }

  async function done(): Promise<void> {
    // Done is a wish for the note a link named, also when only its name is there yet.
    if (!(await keep(fresh && typed.trim() !== ""))) return;
    // More may be typed while a save is on its way.
    while (changed) if (!(await keep())) return;
    if (fresh) {
      onclose();
      return;
    }
    parts = undefined;
    editing = false;
    await format(typed);
    parts ??= null;
    page?.focus();
  }

  async function keepCopy(): Promise<void> {
    saving = true;
    const { written, message } = await saveCopy(ctx.api, {
      parent: null,
      name: entry?.name ?? named ?? nameOf(typed),
      text: typed,
    });
    saving = false;
    if (!written) {
      failure = message;
      return;
    }
    ctx.toast(`Your text is in ${titleOf(written.name)}, in your own Notes.`);
    discard();
  }

  function discard(): void {
    desk.drop(id);
    if (!entry) {
      base = undefined;
      text = start;
      onclose();
      return;
    }
    failure = "";
    alone = false;
    base = undefined;
    editing = false;
    phase = "loading";
    void load();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey)
      return;
    const key = event.key.toLowerCase();
    if (key === "s" && editing) void keep();
    else if (key === "e" && canEdit && !lost && phase === "ready")
      void (editing ? done() : edit());
    else return;
    event.preventDefault();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="pane" {onkeydown}>
  {#if !lost || changed}
    <header>
      {#if onback}
        <IconButton
          label="Back to the notes"
          icon="chevron-left"
          onclick={onback}
        />
      {/if}
      <h1>{title}</h1>
      <p class="said" role="status">
        {saving ? "Saving…" : editing && changed ? "Not saved yet" : said}
      </p>
      {#if phase === "ready" && (fresh || base !== undefined) && !lost}
        {#if editing}
          <Button
            variant="primary"
            loading={saving}
            onclick={() => void done()}
          >
            Done
          </Button>
        {:else if canEdit}
          {#if entry}
            <Button
              variant="quiet"
              onclick={() => {
                renaming = true;
              }}
            >
              Rename
            </Button>
          {/if}
          <Button onclick={() => void edit()}>Edit</Button>
        {/if}
      {/if}
    </header>
  {/if}
  {#if lost && changed}
    <div class="alert" role="alert">
      <p>You can no longer open this notebook. Your text is not saved.</p>
      <Button size="sm" loading={saving} onclick={() => void keepCopy()}>
        Save a copy in my Home
      </Button>
    </div>
  {:else if failure}
    <div class="alert" role="alert">
      <p>{failure}</p>
      {#if alone}
        <Button size="sm" loading={saving} onclick={() => void keepCopy()}>
          Save a copy in my Home
        </Button>
      {:else}
        <Button size="sm" loading={saving} onclick={() => void keep()}>
          Save note
        </Button>
      {/if}
      <Button size="sm" variant="quiet" onclick={discard}>
        Discard my changes
      </Button>
    </div>
  {/if}
  {#if fresh && !lost}<p class="who">{who}</p>{/if}
  <!-- Focusable, so the keyboard can scroll a long note and focus has a place after Done. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="body"
    class:text={phase === "ready" && !editing && text.trim() !== ""}
    bind:this={page}
    tabindex={editing ? undefined : 0}
    role="region"
    aria-label={lost && !changed ? "Note" : title}
  >
    {#if lost && !changed}
      <EmptyState
        icon="lock"
        title="You can no longer open this notebook"
        description="Someone may have stopped sharing it, or it was removed."
      />
    {:else if phase === "loading"}
      <div class="center"><Spinner label="Opening note" /></div>
    {:else if phase === "failed" && problem}
      <ProblemView {problem} onretry={() => void load()} />
    {:else if phase === "large" || phase === "binary"}
      <EmptyState
        icon="file-text"
        title={phase === "large"
          ? "This note is too long to show here"
          : "This note can't be shown as text"}
        description="It is unchanged. You can open or download it in Files."
      >
        {#snippet actions()}
          <Button
            onclick={() =>
              void ctx.openModule("files", `/file/${entry?.id ?? ""}`)}
          >
            Open in Files
          </Button>
        {/snippet}
      </EmptyState>
    {:else if editing}
      <Editor
        bind:this={area}
        bind:text
        label={entry ? `Text of ${title}` : "Text of the new note"}
        placeholder={fresh && !named ? "The first line is the name" : undefined}
        find={(words: string) => tree?.offers(words, place) ?? []}
        oninput={() => {
          said = "";
        }}
      />
    {:else if parts?.length}
      <NoteView
        tree={parts}
        known={({ name }: NoteLink) =>
          !name || tree?.resolve(name, place) !== undefined}
        onfollow={(link: NoteLink) => {
          if (link.name) onfollow(link, place);
          else goToHeading(page, link.heading);
        }}
        {ontag}
        picture={pictureAt}
        ticks={canEdit && !lost ? ticks : undefined}
      />
    {:else if text.trim()}
      <pre>{text}</pre>
    {:else}
      <EmptyState icon="file-text" title="This note is empty" />
    {/if}
    {#if entry && !lost && phase === "ready" && !editing}
      <LinkedFrom api={ctx.api} id={entry.id} {tree} {onopen} />
    {/if}
  </div>
</div>

{#if entry && canEdit && !lost}
  <Rename
    {ctx}
    note={entry}
    {shared}
    bind:open={renaming}
    onrenamed={() => {
      onsaved();
    }}
  />
{/if}

<style>
  .pane {
    display: flex;
    flex-direction: column;
    block-size: 100%;
    min-inline-size: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: var(--control-lg);
    padding: var(--space-2) var(--space-4);
  }
  h1 {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .said {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    white-space: nowrap;
  }
  .who {
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    margin: 0 auto;
    padding-inline: var(--space-4);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .alert {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-block: 1px solid var(--line);
    background: var(--surface-sunken);
  }
  .alert p {
    flex: 1 1 16rem;
    margin: 0;
  }
  .body {
    flex: 1;
    display: grid;
    min-block-size: 0;
    overflow-y: auto;
  }
  .body.text {
    align-content: start;
  }
  .body:focus-visible {
    outline: none;
    box-shadow: inset var(--focus-ring);
  }
  .center {
    display: grid;
    place-items: center;
  }
  pre {
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    margin: 0;
    padding: var(--space-4);
    justify-self: center;
    font: var(--type-body-touch);
    letter-spacing: var(--type-body-touch-tracking);
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
