<script module lang="ts">
  // Fetch recovery support while Files still has a connection.
  const loadRecovery = () => import("./DraftCopy.svelte").catch(() => null);
  let recovery = $state.raw(loadRecovery());
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import type { Note, Snapshot } from "./device-draft.ts";
  import type { MayLeave } from "./leave.ts";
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
  import { previewOf } from "./open.ts";
  import { uploads } from "./upload.ts";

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

  /** Where a separate file goes; null for Notes in the person's Home. */
  let folder = $state(untrack(() => parent));
  const place = $derived(folder ? label : "Notes in your Home");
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
  // A textarea hands back LF only; a note written with CRLF keeps it.
  let crlf = $state(false);
  const typed = $derived(crlf ? text.replace(/\r?\n/g, "\r\n") : text);
  /** The note has changes that closing or leaving saves; a new note has none until it exists. */
  // A function: a save that ends after the editor is gone still asks, and a derived value is stale.
  const unsaved = (): boolean =>
    name !== "" &&
    (base !== undefined || source !== undefined) &&
    typed !== savedText &&
    typed !== settled;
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
        (item.size ?? 0) > NOTE_LIMIT ? null : await readNote(ctx.api, item.id, signal);
      if (!found) {
        error = "This note exceeds 1 MiB.";
        return;
      }
      if (signal.aborted) return;
      await read(new File([found.bytes], item.name));
      crlf = text.includes("\r\n");
      if (!name) return;
      savedText = typed;
      if (found.etag) base = { file: item.id, etag: found.etag, text };
    } catch (failure) {
      if (!signal.aborted) problem = toProblem(failure);
    } finally {
      reading = false;
    }
  }

  async function read(file: File | undefined): Promise<void> {
    if (!file) return;
    error = "";
    if (!/\.(md|markdown)$/i.test(file.name) || file.size > NOTE_LIMIT) {
      error = "Choose a .md or .markdown file up to 1 MiB.";
      return;
    }
    reading = true;
    try {
      text = new TextDecoder("utf-8", { fatal: true }).decode(
        await file.arrayBuffer(),
      );
      name = file.name;
    } catch {
      error = "Could not read the file as UTF-8 Markdown.";
    } finally {
      reading = false;
    }
  }

  function show(file: File | undefined): void {
    if (!file) return;
    error = "";
    if (previewOf(file.type) !== "image" || file.size > 16 * 1024 * 1024) {
      error = "Choose a PNG, JPEG, GIF, WebP or AVIF image up to 16 MiB.";
      return;
    }
    map = file;
  }

  /** The saves so far, one after another. */
  let running = Promise.resolve();
  function save(quiet = false): Promise<void> {
    return (running = running.then(async () => {
      const from = base;
      const sent = typed;
      if (!unsaved()) return;
      notice = error = "";
      const refused = !sent
        ? "An empty note is not saved. The note keeps its earlier text."
        : "This text can only be saved as a separate file.";
      saving = true;
      const report =
        from && sent
          ? await saveNote(ctx.api, { base: from, parent: folder, name, text: sent })
          : { message: refused };
      finish(report, sent, quiet);
    }));
  }

  function copy(): Promise<void> {
    return (running = running.then(async () => {
      const sent = typed;
      saving = true;
      notice = error = "";
      finish(await saveCopy(ctx.api, { parent: folder, name, text: sent }), sent);
    }));
  }

  /** What stays unsaved when the person leaves, while they are asked about it. */
  let question = $state<string>();
  let answer: (leave: boolean) => void = () => undefined;
  let leaving: Promise<boolean> | undefined;

  /** Saves what is unsaved, and asks before text goes that could not be saved. */
  export function mayLeave(): MayLeave {
    if (!unsaved() && !saving) return true;
    return (leaving ??= leave().finally(() => {
      leaving = undefined;
      question = undefined;
    }));
  }

  async function leave(): Promise<boolean> {
    const answered = new Promise<boolean>((resolve) => {
      answer = resolve;
    });
    const slow = setTimeout(() => {
      question = `${name} is still being saved.`;
    }, 1000);
    let over = false;
    const attempt = async (): Promise<void> => {
      await save(true);
      if (over) return;
      // Words typed while an older text was saved have no refusal to tell: they are saved next.
      if (unsaved() && !error) return attempt();
      clearTimeout(slow);
      if (unsaved()) question = error;
      else answer(true);
    };
    void attempt();
    const yes = await answered;
    over = true;
    clearTimeout(slow);
    if (yes) settled = typed;
    else if (unsaved()) open = true;
    return yes;
  }

  onMount(() =>
    ctx.window.onBeforeClose(() => {
      const may = mayLeave();
      if (may === true) return true;
      // Hub goes on by itself after five seconds without an answer.
      let late = false;
      const wait = new Promise<boolean>((resolve) =>
        setTimeout(() => {
          late = true;
          resolve(false);
        }, 4000),
      );
      return Promise.race([
        may.then((yes) => {
          if (yes && late) ctx.window.close();
          return yes;
        }),
        wait,
      ]);
    }),
  );

  /** With `quiet`, a failure is told by whoever asked for the save. */
  function finish({ message, written, alone }: Report, sent: string, quiet = false): void {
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
    if (written && typed === sent) discard();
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
    notice = `${name} was created in ${label}. Save note now updates it.`;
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
    settled = typed;
    open = false;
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
    else if (typed === savedText) discard();
    else if (unsaved()) void save();
  }}
  bind:open
  title={name || (source?.name ?? "Edit offline note")}
  fullscreen
  fill
>
  <div class="editor">
    {#if name}
      <textarea
        aria-label="Markdown"
        readonly={busy}
        bind:value={text}
        oninput={() => {
          notice = "";
        }}
      ></textarea>
      <label>
        Map or photo<input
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
        <Spinner label="Opening note" />
      {:else if problem}
        <ProblemView {problem} />
      {/if}
    {:else}
      <label>
        Markdown file<input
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
          Save note updates {name}. Closing the editor or leaving does the same. If
          someone else changed it meanwhile, nothing is overwritten and your text is
          saved as a separate file. Save a copy leaves {name} unchanged.
        {:else if created}
          The note is saved in {place} when you choose Create note. If the name is
          taken, both files are kept.
        {:else}
          Only the note will upload to {place} as a separate copy.
        {/if}
        {#if !base}
          Unsaved edits last until you {uploadSource ? "close this Files window" : "leave this note"}.
        {/if}
      </p>
    {/if}
    {#if parent && open && !reading && (!source || name)}
      {#await recovery then module}
        {#if module}
          {@const DraftCopy = module.default}
          <DraftCopy {ctx} {parent} {name} text={typed} {base} bind:busy bind:snapshot restore={(note: Note) => {
            name = note.name;
            text = note.text;
            crlf = note.text.includes("\r\n");
            base = note.base;
            error = "";
          }} />
        {:else}
          <p>Reconnect to enable device copies.</p>
          <Button onclick={() => { recovery = loadRecovery(); }}>Retry device storage</Button>
        {/if}
      {/await}
    {/if}
    {#if inFolder !== undefined && pending === undefined && !saving}<p role="status">
        {text === inFolder
          ? `${name} was created in ${label}.`
          : `The first version of ${name} is already in ${label}. Create note saves your changes as a separate copy.`}
      </p>{/if}
    {#if pending !== undefined}<p role="status">
        {created ? "Note" : "Copy"} queued. Check Uploads for progress or retry.
      </p>{/if}
    {#if saving}<p role="status">Saving…</p>{/if}
    {#if notice}<p role="status">{notice}</p>{/if}
    {#if name}
      {#if confirming}
        <p role="alert">
          Discard this draft? {created || base
            ? "Files already in the folder stay unchanged."
            : "Your local file stays unchanged."}
        </p>
        <Button
          onclick={() => {
            confirming = false;
          }}
        >
          Keep editing
        </Button>
        <Button
          variant="danger"
          onclick={() => {
            settled = typed;
            open = false;
            discard();
          }}
        >
          Discard
        </Button>
      {:else}
        <Button
          variant="quiet"
          onclick={() => {
            confirming = true;
          }}
        >
          Discard draft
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
      Close
    </Button>
    {#if base}
      <Button disabled={busy || saving || !text || pending !== undefined} onclick={upload}>
        {folder ? "Save a copy" : "Save a copy in Notes"}
      </Button>
      <Button
        variant="primary"
        disabled={busy || saving || !text || typed === base.text}
        onclick={() => void save()}
      >
        Save note
      </Button>
    {:else}
      <Button
        variant="primary"
        disabled={busy || saving || !name || !text || text === inFolder || pending !== undefined}
        onclick={upload}
      >
        {created ? "Create note" : "Upload copy"}
      </Button>
    {/if}
  {/snippet}
</Dialog>

{#if question !== undefined}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) answer(false);
      }
    }
    title="Leave without saving?"
    description={`${name}: ${question}`}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          answer(false);
        }}
      >
        Keep editing
      </Button>
      <Button
        variant="danger"
        onclick={() => {
          answer(true);
        }}
      >
        Leave without saving
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    block-size: 100%;
  }
  textarea {
    flex: 1;
    min-block-size: calc(var(--space-16) * 3);
    font: var(--type-code);
    padding: var(--space-2);
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--line);
  }
  textarea:focus-visible,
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
