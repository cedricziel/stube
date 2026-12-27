<script module lang="ts">
  // Fetch recovery support while Files still has a connection.
  const loadRecovery = () => import("./DraftCopy.svelte").catch(() => null);
  let recovery = $state.raw(loadRecovery());
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import type { Note, Snapshot } from "./device-draft.ts";
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { fileContent, toProblem, type FileNode } from "./api.ts";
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
    discard,
  }: {
    open: boolean;
    ctx: ModuleContext;
    source?: FileNode;
    /** The name of a new, blank note; it has no file anywhere until it is uploaded. */
    created?: string;
    parent: string;
    label: string;
    uploadSource: symbol;
    discard: () => void;
  } = $props();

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
        pending = undefined;
      }
    }),
  );
  let error = $state("");
  let confirming = $state(false);
  let busy = $state(false);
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

  const limit = 1024 * 1024;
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
      if ((item.size ?? 0) > limit) {
        error = "This note exceeds 1 MiB.";
        return;
      }
      const response = await fileContent(ctx.api, item.id, false, signal);
      const reader = response.body?.getReader();
      if (!reader) throw new Error("Missing file body");
      // A newer version may be larger than the one in the folder listing.
      const bytes = new Uint8Array(limit);
      let size = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (size + value.byteLength > limit) {
          error = "This note exceeds 1 MiB.";
          await reader.cancel();
          return;
        }
        bytes.set(value, size);
        size += value.byteLength;
      }
      if (!signal.aborted) await read(new File([bytes.subarray(0, size)], item.name));
    } catch (failure) {
      if (!signal.aborted) problem = toProblem(failure);
    } finally {
      reading = false;
    }
  }

  async function read(file: File | undefined): Promise<void> {
    if (!file) return;
    error = "";
    if (!/\.(md|markdown)$/i.test(file.name) || file.size > limit) {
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

  function upload(): void {
    const file = new File([text], name, { type: "text/markdown" });
    const sent = text;
    // A new note that reached the folder leaves no draft behind, unless someone is looking at
    // it or has edited it since.
    const completed = (): void => {
      if (!alive) return;
      if (!open && text === sent) {
        discard();
        return;
      }
      inFolder = sent;
      pending = undefined;
    };
    [pending] = uploads.add(
      [{ parent, file }],
      uploadSource,
      created ? completed : undefined,
    );
    open = false;
  }
</script>

<Dialog
  onclose={() => {
    confirming = false;
    if (!name && (source || !reading)) discard();
    else if (created && (!text || text === inFolder)) discard();
  }}
  bind:open
  title={source?.name ?? (name || "Edit offline note")}
  fullscreen
  fill
>
  <div class="editor">
    {#if name}
      <textarea aria-label="Markdown" readonly={busy} bind:value={text}></textarea>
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
        {#if created}
          The note is saved in {label} when you choose Create note. If the name is
          taken, both files are kept.
        {:else}
          Only the note will upload to {label} as a separate copy.
        {/if}
        Unsaved edits last until you close this Files window.
      </p>
    {/if}
    {#if open && !reading && (!source || name)}
      {#await recovery then module}
        {#if module}
          {@const DraftCopy = module.default}
          <DraftCopy {ctx} {parent} {name} {text} bind:busy bind:snapshot restore={(note: Note) => {
            name = note.name;
            text = note.text;
            error = "";
          }} />
        {:else}
          <p>Reconnect to enable device copies.</p>
          <Button onclick={() => { recovery = loadRecovery(); }}>Retry device storage</Button>
        {/if}
      {/await}
    {/if}
    {#if inFolder !== undefined && pending === undefined}<p role="status">
        {text === inFolder
          ? `${name} was created in ${label}.`
          : `The first version of ${name} is already in ${label}. Create note saves your changes as a separate copy.`}
      </p>{/if}
    {#if pending !== undefined}<p role="status">
        {created ? "Note" : "Copy"} queued. Check Uploads for progress or retry.
      </p>{/if}
    {#if name}
      {#if confirming}
        <p role="alert">
          Discard this draft? {created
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
    <Button
      variant="primary"
      disabled={busy || !name || !text || text === inFolder || pending !== undefined}
      onclick={upload}
    >
      {created ? "Create note" : "Upload copy"}
    </Button>
  {/snippet}
</Dialog>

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
