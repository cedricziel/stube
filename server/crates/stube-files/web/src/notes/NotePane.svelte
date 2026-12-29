<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onDestroy, onMount, tick } from "svelte";
  import { toProblem } from "../api.ts";
  import { readNote as parse } from "../note-read.ts";
  import { type Base, readNote, saveCopy } from "../note-save.ts";
  import type { NotePart } from "../note-tree.ts";
  import NoteView from "../NoteView.svelte";
  import type { Entry } from "./api.ts";
  import type { Desk } from "./desk.ts";
  import { titleOf } from "./tree.ts";

  /** One note, read or edited in its place. The window gives each note a pane of its own. */
  let {
    ctx,
    desk,
    entry,
    canEdit,
    lost,
    onback,
    onsaved,
  }: {
    ctx: ModuleContext;
    desk: Desk;
    entry: Entry;
    canEdit: boolean;
    /** The person may no longer open the notebook. */
    lost: boolean;
    /** Set where the note takes the place of the folders. */
    onback?: (() => void) | undefined;
    /** A save reached the server; `copy` is the separate file it went to, if any. */
    onsaved: (copy: string | undefined) => void;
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
  let editing = $state(false);
  let saving = $state(false);
  let failure = $state("");
  /** The person can add no file beside this note, so their text can only go to their Home. */
  let alone = $state(false);
  let said = $state("");
  let area: HTMLTextAreaElement | undefined = $state();
  let page: HTMLElement | undefined = $state();
  let gone = false;

  const typed = $derived(crlf ? text.replace(/\r?\n/g, "\r\n") : text);
  const changed = $derived(base !== undefined && typed !== base.text);
  const title = $derived(titleOf(entry.name));

  onMount(() => {
    void open();
    const hidden = (): void => {
      if (document.hidden) void keep();
    };
    // A phone may end a page it hid, and nothing runs after that.
    document.addEventListener("visibilitychange", hidden);
    return () => {
      document.removeEventListener("visibilitychange", hidden);
    };
  });
  onDestroy(() => {
    gone = true;
    void keep();
  });

  // Somebody else's change shows by itself, unless there is text of one's own to keep.
  let seen: string | undefined;
  $effect(() => {
    const now = entry.modified_at;
    if (seen !== undefined && seen !== now && !changed && !saving) void load();
    seen = now;
  });

  async function open(): Promise<void> {
    const left = await desk.left(entry.id);
    if (gone) return;
    if (!left) {
      await load();
      return;
    }
    crlf = left.text.includes("\r\n");
    text = left.text;
    base = left.base;
    phase = "ready";
    editing = true;
    failure = "This text is not saved yet.";
  }

  async function load(): Promise<void> {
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
      let read: string;
      try {
        // A byte order mark stays in the text, so a save keeps it.
        read = new TextDecoder("utf-8", {
          fatal: true,
          ignoreBOM: true,
        }).decode(found.bytes);
      } catch {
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
    const next = await parse(source.replace(/^\uFEFF/, ""), ctx.signal);
    if (source === typed) parts = next;
  }

  /** Puts what was typed into the file. True when nothing is left to save. */
  async function keep(): Promise<boolean> {
    if (!changed || !base) return true;
    const sent = typed;
    saving = true;
    failure = said = "";
    const report = await desk.save(entry.id, {
      base,
      parent: entry.parent,
      name: entry.name,
      text: sent,
    });
    saving = false;
    const { written } = report;
    alone = report.alone === true;
    if (!written) {
      failure = alone
        ? `Someone else changed ${title} meanwhile, and you can't add notes to this folder. Your text is still here.`
        : report.message;
      if (gone) ctx.toast(`${title}: ${failure}`, { kind: "error" });
      return false;
    }
    if (written.copy) {
      ctx.toast(
        `Someone else changed ${title} meanwhile. Their text is kept, and yours is in ${titleOf(written.name)}.`,
      );
      // The other note shows what was typed; this one is theirs again.
      base = undefined;
    } else {
      base = written.base ?? { ...base, text: sent };
      said = "Saved";
    }
    onsaved(gone ? undefined : written.copy);
    return true;
  }

  async function edit(): Promise<void> {
    editing = true;
    await tick();
    area?.focus();
    area?.setSelectionRange(0, 0);
    if (area) area.scrollTop = 0;
  }

  async function done(): Promise<void> {
    if (!(await keep())) return;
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
      name: entry.name,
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
    desk.drop(entry.id);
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
      {#if phase === "ready" && base && !lost}
        {#if editing}
          <Button
            variant="primary"
            loading={saving}
            onclick={() => void done()}
          >
            Done
          </Button>
        {:else if canEdit}
          <Button onclick={() => void edit()}>Edit</Button>
        {/if}
      {/if}
    </header>
  {/if}
  {#if lost && changed}
    <p class="alert" role="alert">
      You can no longer open this notebook. Your text is not saved. Copy it
      before you leave.
    </p>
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
  <!-- Focusable, so the keyboard can scroll a long note and focus has a place after Done. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="body"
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
            onclick={() => void ctx.openModule("files", `/file/${entry.id}`)}
          >
            Open in Files
          </Button>
        {/snippet}
      </EmptyState>
    {:else if editing}
      <textarea
        bind:this={area}
        bind:value={text}
        aria-label="Text of {title}"
        spellcheck="true"
        oninput={() => {
          said = "";
        }}></textarea>
    {:else if parts?.length}
      <NoteView tree={parts} />
    {:else if text.trim()}
      <pre>{text}</pre>
    {:else}
      <EmptyState icon="file-text" title="This note is empty" />
    {/if}
  </div>
</div>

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
  .body:focus-visible {
    outline: none;
    box-shadow: inset var(--focus-ring);
  }
  .center {
    display: grid;
    place-items: center;
  }
  textarea,
  pre {
    box-sizing: border-box;
    inline-size: min(100%, 45rem);
    margin: 0;
    padding: var(--space-4);
    justify-self: center;
    font: var(--type-body-touch);
    letter-spacing: var(--type-body-touch-tracking);
  }
  textarea {
    block-size: 100%;
    border: 0;
    background: none;
    color: var(--ink);
    resize: none;
  }
  textarea:focus-visible {
    outline: none;
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
