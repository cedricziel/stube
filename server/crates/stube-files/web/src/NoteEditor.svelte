<script module lang="ts">
  // Fetch recovery support while Files still has a connection.
  const loadRecovery = () => import("./DraftCopy.svelte").catch(() => null);
  let recovery = $state.raw(loadRecovery());
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { Asking } from "./asking.svelte.ts";
  import type { Note, Snapshot } from "./device-draft.ts";
  import { inTime, type MayLeave } from "./leave.ts";
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { toProblem, type FileNode } from "./api.ts";
  import {
    holding,
    NOTE_LIMIT,
    readNote,
    save as saveNote,
    saveCopy,
    type Base,
    type Report,
  } from "./note-save.ts";
  import { Button, Dialog, Spinner, ProblemView } from "@stube/ui";
  import LeaveQuestion from "./LeaveQuestion.svelte";
  import { previewOf } from "./open.ts";
  import { editorTexts } from "./texts/editor.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { noteTexts } from "./texts/note.ts";
  import { uploads } from "./upload.ts";
  import Writer from "./write/Writer.svelte";

  let {
    open = $bindable(),
    ctx,
    source,
    created,
    parent,
    label,
    uploadSource,
    onsaved,
    discard,
  }: {
    open: boolean;
    ctx: ModuleContext;
    source?: FileNode;
    /** The name of a new, blank note; it has no file anywhere until it is uploaded. */
    created?: string;
    /** Null when the person cannot see the note's folder. */
    parent: string | null;
    label: string;
    /** The window whose Uploads show a copy; without one the editor saves it itself. */
    uploadSource?: symbol;
    /** Called when the note has other text now, from here or from someone else. */
    onsaved?: () => void;
    discard: () => void;
  } = $props();

  const t = noteTexts();
  const says = editorTexts();
  const { unread } = frameTexts();

  /** Where a separate file goes; null for Notes in the person's Home. */
  let folder = $state(untrack(() => parent));
  const place = $derived(folder ? label : null);
  let name = $state(untrack(() => created ?? ""));
  let text = $state("");
  let alive = true;
  onDestroy(() => {
    alive = false;
  });
  let pending = $state<string>();
  /** The text a new note was created with, once it is in the folder. */
  let inFolder = $state<string>();
  $effect(() =>
    uploads.subscribe(() => {
      if (
        pending &&
        !uploads.items.some(
          (item) => item.id === pending && item.state !== "cancelled",
        )
      ) {
        pending = settled = undefined;
      }
    }),
  );
  let error = $state("");
  let confirming = $state(false);
  let busy = $state(false);
  /** The version Save note replaces; without one the text can only become a new file. */
  let base = $state.raw<Base>();
  let saving = $state(false);
  /** The note's text as it was read or last saved. */
  let savedText = $state<string>();
  /** A text that needs no save here: it is queued as a copy, or the person gave it up. */
  let settled = $state<string>();
  let notice = $state("");
  let markdown = $state(false);
  /** The note has changes that closing or leaving saves; a new note has none until it exists. */
  // A function: a save that ends after the editor is gone still asks, and a derived value is stale.
  const unsaved = (): boolean =>
    name !== "" &&
    (base !== undefined || source !== undefined) &&
    text !== savedText &&
    text !== settled;
  let snapshot = $state.raw<Snapshot>();
  let reading = $state(false);
  let map = $state.raw<File>();
  let url = $state("");
  $effect(() => {
    if (!map) return;
    const source = URL.createObjectURL(map);
    url = source;
    return () => {
      URL.revokeObjectURL(source);
    };
  });

  let problem = $state.raw<ProblemError>();

  onMount(() => {
    if (!source) return;
    const leave = new AbortController();
    void load(source, AbortSignal.any([ctx.signal, leave.signal]));
    return () => {
      leave.abort();
    };
  });

  async function load(item: FileNode, signal: AbortSignal): Promise<void> {
    reading = true;
    try {
      const found =
        (item.size ?? 0) > NOTE_LIMIT
          ? null
          : await readNote(ctx.api, item.id, signal);
      if (!found) {
        error = says.refused.tooLong;
        return;
      }
      if (signal.aborted) return;
      await read(new File([found.bytes], item.name));
      if (!name) return;
      savedText = text;
      if (found.etag) base = { file: item.id, etag: found.etag, text };
    } catch (failure) {
      if (!signal.aborted) problem = toProblem(failure, unread);
    } finally {
      reading = false;
    }
  }

  async function read(file: File | undefined): Promise<void> {
    if (!file) return;
    error = "";
    if (!/\.(md|markdown)$/i.test(file.name) || file.size > NOTE_LIMIT) {
      error = says.refused.notNote;
      return;
    }
    reading = true;
    try {
      text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
        await file.arrayBuffer(),
      );
      name = file.name;
    } catch {
      error = says.refused.notText;
    } finally {
      reading = false;
    }
  }

  function show(file: File | undefined): void {
    if (!file) return;
    error = "";
    if (previewOf(file.type) !== "image" || file.size > 16 * 1024 * 1024) {
      error = says.refused.notPicture;
      return;
    }
    map = file;
  }

  /** The saves so far, one after another. */
  let running = Promise.resolve();
  function save(quiet = false): Promise<void> {
    return (running = running.then(async () => {
      const from = base;
      const sent = text;
      if (!unsaved()) return;
      notice = error = "";
      const refused = !sent ? says.refused.empty : says.refused.alone;
      saving = true;
      const report =
        from && sent
          ? await saveNote(
              ctx.api,
              { base: from, parent: folder, name, text: sent },
              t,
            )
          : { message: refused };
      finish(report, sent, quiet);
    }));
  }

  function copy(): Promise<void> {
    return (running = running.then(async () => {
      const sent = text;
      saving = true;
      notice = error = "";
      finish(
        await saveCopy(ctx.api, { parent: folder, name, text: sent }, t),
        sent,
      );
    }));
  }

  const asking = new Asking(t);
  /** Saves what is unsaved, and asks before text goes that could not be saved. */
  export function mayLeave(): MayLeave {
    if (!unsaved() && !saving) return true;
    return leave();
  }

  async function leave(): Promise<boolean> {
    const yes = await asking.leave({
      name,
      unsaved,
      save: () => save(true),
      why: () => error,
    });
    if (yes) settled = text;
    else if (unsaved()) open = true;
    return yes;
  }

  onMount(() =>
    ctx.window.onBeforeClose(() => {
      const may = mayLeave();
      if (may === true) return true;
      return inTime(ctx, may);
    }),
  );

  /** With `quiet`, a failure is told by whoever asked for the save. */
  function finish(
    { message, written, alone }: Report,
    sent: string,
    quiet = false,
  ): void {
    saving = false;
    if (alone) folder = null;
    if (written?.parent) folder = written.parent;
    if (written || alone) onsaved?.();
    if (written) {
      base = written.base;
      name = written.name;
      savedText = sent;
      notice = message;
    } else error = message;
    if ((open && alive) || (quiet && !written)) return;
    ctx.toast(written ? message : `${name}: ${message}`, {
      kind: written ? "success" : "error",
    });
    if (written && text === sent) discard();
  }

  /** A note that was just created is saved in place from now on, once its version is known. */
  async function follow(file: FileNode, sent: string): Promise<void> {
    saving = true;
    const next = await holding(ctx.api, file.id, sent, ctx.signal).catch(
      () => undefined,
    );
    saving = false;
    if (!next || !alive) return;
    base = next;
    name = file.name;
    savedText = sent;
    inFolder = undefined;
    notice = says.createdUpdates(name, label);
  }

  function upload(): void {
    if (!uploadSource || !folder) {
      void copy();
      return;
    }
    const file = new File([text], name, { type: "text/markdown" });
    const sent = text;
    // A new note that reached the folder leaves no draft behind, unless someone is looking at
    // it or has edited it since.
    const completed = (file: FileNode): void => {
      if (!alive) return;
      if (!open && text === sent) {
        discard();
        return;
      }
      inFolder = sent;
      pending = undefined;
      void follow(file, sent);
    };
    [pending] = uploads.add(
      [{ parent: folder, file }],
      uploadSource,
      created ? completed : undefined,
    );
    settled = text;
    open = false;
  }

  /** The button that asked is gone, and the answers may be below what is seen. */
  function ask(question: HTMLElement): void {
    question.querySelector("button")?.focus();
    question.scrollIntoView({ block: "end" });
  }
</script>

<svelte:document
  onvisibilitychange={() => {
    // A phone may stop the app from here on without another word.
    if (document.visibilityState === "hidden" && unsaved()) void save(true);
  }}
/>
<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (!unsaved() && !saving) return;
    event.preventDefault();
    void save(true);
  }}
/>
<Dialog
  onclose={() => {
    confirming = false;
    if (!name && (source || !reading)) discard();
    else if (created && (!text || text === inFolder)) discard();
    else if (text === savedText) discard();
    else if (unsaved()) void save();
  }}
  bind:open
  title={name || (source?.name ?? says.title)}
  fullscreen
  fill
>
  <div class="editor">
    {#if name}
      <div class="page">
        <Writer
          label={t.page.textOf(name)}
          placeholder={t.page.write}
          focused={created !== undefined}
          source={markdown}
          readonly={busy}
          bind:text
          oninput={() => {
            notice = "";
          }}
        />
      </div>
      <div>
        <Button
          variant="quiet"
          size="sm"
          onclick={() => {
            markdown = !markdown;
          }}
        >
          {markdown ? t.menu.finished : t.menu.markdown}
        </Button>
      </div>
      <label>
        {says.map}<input
          type="file"
          accept="image/png,image/jpeg,image/gif,image/webp,image/avif"
          onchange={(event) => {
            show(event.currentTarget.files?.[0]);
          }}
        />
      </label>
      {#if map && url}
        <img src={url} alt={map.name} />
      {/if}
    {:else if source}
      {#if reading}
        <Spinner label={t.opening} />
      {:else if problem}
        <ProblemView {problem} />
      {/if}
    {:else}
      <label>
        {says.file}<input
          type="file"
          disabled={reading || busy}
          onchange={(event) => void read(event.currentTarget.files?.[0])}
        />
      </label>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if !source || name}
      <p>
        {#if base}
          {says.about.updates(name)}
        {:else}
          {created ? says.about.creates(place) : says.about.uploads(place)}
          {says.about.lasts(uploadSource !== undefined)}
        {/if}
      </p>
    {/if}
    {#if parent && open && !reading && (!source || name)}
      {#await recovery then module}
        {#if module}
          {const DraftCopy = $derived(module.default)}
          <DraftCopy
            {ctx}
            {parent}
            {name}
            {text}
            {base}
            bind:busy
            bind:snapshot
            restore={(note: Note) => {
              name = note.name;
              text = note.text;
              base = note.base;
              error = "";
            }}
          />
        {:else}
          <p>{says.device.offline}</p>
          <Button
            onclick={() => {
              recovery = loadRecovery();
            }}
          >
            {says.device.again}
          </Button>
        {/if}
      {/await}
    {/if}
    {#if inFolder !== undefined && pending === undefined && !saving}<p
        role="status"
      >
        {text === inFolder
          ? says.created(name, label)
          : says.createdEarlier(name, label)}
      </p>{/if}
    {#if pending !== undefined}<p role="status">
        {says.queued(created !== undefined)}
      </p>{/if}
    {#if saving}<p role="status">{t.status.saving}</p>{/if}
    {#if notice}<p role="status">{notice}</p>{/if}
    {#if name}
      {#if confirming}
        <div class="question" {@attach ask}>
          <p role="alert">
            {says.discard.sure(created !== undefined || base !== undefined)}
          </p>
          <Button
            onclick={() => {
              confirming = false;
            }}
          >
            {says.discard.keep}
          </Button>
          <Button
            variant="danger"
            onclick={() => {
              settled = text;
              open = false;
              discard();
            }}
          >
            {says.discard.yes}
          </Button>
        </div>
      {:else}
        <Button
          variant="quiet"
          onclick={() => {
            confirming = true;
          }}
        >
          {says.discard.draft}
        </Button>
      {/if}
    {/if}
  </div>
  {#snippet actions()}
    <Button
      onclick={() => {
        open = false;
      }}
    >
      {says.close}
    </Button>
    {#if base}
      <Button
        disabled={busy || saving || !text || pending !== undefined}
        onclick={upload}
      >
        {folder ? says.copy : says.copyHome}
      </Button>
      <Button
        variant="primary"
        disabled={busy || saving || !text || text === base.text}
        onclick={() => void save()}
      >
        {says.save}
      </Button>
    {:else}
      <Button
        variant="primary"
        disabled={busy ||
          saving ||
          !name ||
          !text ||
          text === inFolder ||
          pending !== undefined}
        onclick={upload}
      >
        {created ? says.create : says.upload}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<LeaveQuestion {asking} />

<style>
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    block-size: 100%;
  }
  .question {
    display: grid;
    gap: var(--space-3);
  }
  .page {
    flex: 1;
    min-block-size: calc(var(--space-16) * 3);
    overflow-y: auto;
    display: grid;
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--line);
  }
  .page:focus-within,
  input:focus-visible {
    box-shadow: var(--focus-ring);
  }
  input {
    min-block-size: var(--touch-target);
    display: block;
    max-inline-size: 100%;
  }
  img {
    max-inline-size: 100%;
    align-self: center;
    flex: none;
  }
  p {
    margin: 0;
    color: var(--ink-muted);
  }
</style>
