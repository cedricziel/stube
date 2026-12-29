<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import {
    type FileNode,
    fileContent,
    fileContentPath,
    fileContentUrl,
    getNode,
    toProblem,
  } from "./api.ts";
  import type { Letter } from "./document-text.ts";
  import { Formats, iconOf } from "./format.ts";
  import { type Leaving, type MayLeave, inTime } from "./leave.ts";
  import { isNote, readNote } from "./note-read.ts";
  import type { NoteLink } from "./note-marks.ts";
  import type { Ticks } from "./note-tick.ts";
  import type { NotePart } from "./note-tree.ts";
  import {
    NOT_FROM_LINK,
    isCsv,
    type Preview,
    memberPreviewOf,
    mounted,
    previewOf,
  } from "./open.ts";
  import { pictureOf } from "./previews.ts";
  import { saveBlob, saveUrl } from "./save.ts";
  import SourceText from "./SourceText.svelte";

  let {
    ctx,
    id,
    back,
    onclose,
  }: {
    ctx: ModuleContext;
    id: string;
    /** Where Back goes; without it there is no Back. */
    back?: string | undefined;
    /** Set when the viewer is a preview over a window: its button closes it instead of going Back. */
    onclose?: (() => void) | undefined;
  } = $props();

  const formats = $derived(
    new Formats(ctx.session.locale, ctx.session.timeZone),
  );

  let article: HTMLElement | undefined = $state();

  type Shown =
    | { readonly kind: "loading" }
    | {
        readonly kind: "failed";
        readonly problem: ReturnType<typeof toProblem>;
      }
    | {
        readonly kind: "file";
        readonly node: FileNode;
        /** Null offers a download only. */
        readonly preview: Preview | null;
        /** Text, a buffered object URL, or a native media URL; null for download only. */
        readonly body: string | null;
        /** What a link's button says where a recording is too large to play. */
        readonly offer?: string | undefined;
        /** A note's parts; null when only its source is shown, unset for another file. */
        readonly note?: readonly NotePart[] | null | undefined;
        /** The note's checkboxes; unset when its text would not be saved as it is. */
        readonly ticks?: Ticks | undefined;
        /** The text of an office document, once it is there, or the table in a CSV file. */
        readonly letter?: Letter | null;
        /** A PDF's bytes, which `PdfView.svelte` draws. */
        readonly paper?: ArrayBuffer;
      };

  /**
   * Buffered previews stay bounded. Native media uses the authenticated content route, which
   * lets the browser request only the ranges needed for playback and seeking.
   */
  const LIMIT = {
    text: 1024 * 1024,
    buffered: 64 * 1024 * 1024,
    /** Without a stream address, a link holds all of a recording in memory before it plays. */
    played: 16 * 1024 * 1024,
  };
  /** A link's requests are signed in the page, which a media element's own are not. */
  const signed = $derived(ctx.session.kind === "link");
  /** A link cannot read a file on a mounted folder. */
  const withheld = (node: FileNode): boolean =>
    signed && mounted(node);
  let shown = $state.raw<Shown>({ kind: "loading" });
  let downloading = $state(false);
  /** Why a recording stopped: a lost connection may pass, an unknown format does not. */
  let mediaFailed = $state<"lost" | "unplayable" | null>(null);
  let mediaRetry = $state(0);
  /** A note's text as typed instead of formatted. */
  let source = $state(false);
  let tools = $state.raw<Leaving | null>();
  let mayTick = $state(false);
  const ticks = $derived(shown.kind === "file" ? shown.ticks : undefined);
  export function mayLeave(): MayLeave {
    const may = tools?.mayLeave() ?? true;
    if (!ticks?.waiting) return may;
    // A save that takes longer goes on without the page.
    const slow = new Promise((resolve) => setTimeout(resolve, 1000));
    return Promise.race([ticks.flush(), slow]).then(() => may);
  }
  onMount(() =>
    ctx.window.onBeforeClose(() =>
      ticks?.waiting ? inTime(ctx, ticks.flush().then(() => true)) : true,
    ),
  );
  $effect(() => {
    const leaving = ticks;
    return () => void leaving?.flush();
  });

  /** The checkboxes of a note that was read whole, for the version that was read. */
  async function ticksOf(
    node: FileNode, etag: string | null, text: string | undefined, note: readonly NotePart[],
  ): Promise<Ticks | undefined> {
    if (!etag || text === undefined) return undefined;
    const { Ticks } = await import("./note-tick.ts");
    return new Ticks(ctx.api, node.name, { file: node.id, etag, text }, note, {
      show: (base, other) => {
        if (shown.kind === "file" && shown.node.id === node.id)
          shown = { ...shown, body: base.text, ...(other !== undefined && { note: other }) };
      },
      say: (words) => {
        ctx.toast(words, { kind: "error" });
      },
    });
  }
  /** Raised to read a note again that was saved from its page. */
  let reads = $state(0);

  // Each file loads afresh; leaving it cancels its requests and frees its object URL.
  $effect(() => {
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    let url: string | null = null;
    // The editor on the page keeps its draft while the note behind it is read again.
    const again = reads > 0 && untrack(() => shown.kind === "file" && shown.node.id === id);
    if (!again) {
      shown = { kind: "loading" };
      mediaFailed = null;
      mediaRetry = 0;
      source = false;
    }
    void (async () => {
      const node = await getNode(ctx.api, id, signal);
      if (node.kind === "folder") {
        ctx.navigate(`/folder/${node.id}`, { replace: true });
        return null;
      }
      ctx.window.setTitle(node.name);
      let preview =
        !node.available || withheld(node)
          ? null
          : signed
            ? previewOf(node.media_type)
            : memberPreviewOf(node);
      if (preview === "pdf" && signed) preview = null;
      // A host whose media elements send no credential may still have an address they can play.
      const address =
        signed && played(preview)
          ? ctx.api.streamUrl?.(fileContentPath(id, true))
          : undefined;
      const streamed = played(preview) && (!signed || address !== undefined);
      const limit =
        preview === "text"
          ? LIMIT.text
          : signed && played(preview)
            ? LIMIT.played
            : LIMIT.buffered;
      let offer: string | undefined;
      if (preview === "picture") {
        shown = { kind: "file", node, preview, body: null };
        const picture = await pictureOf(ctx.api, node, signal);
        if (signal.aborted) return null;
        if (!picture) return { kind: "file", node, preview: null, body: null } as const;
        url = URL.createObjectURL(picture);
        return { kind: "file", node, preview, body: url } as const;
      }
      if (preview === "letter") {
        shown = { kind: "file", node, preview, body: null };
        const { readLetter } = await import("./document-text.ts");
        const letter = await readLetter(ctx.api, node, signal);
        return letter
          ? ({ kind: "file", node, preview, body: null, letter } as const)
          : ({ kind: "file", node, preview: null, body: null } as const);
      }
      if (!streamed && (node.size ?? 0) > limit) {
        if (signed && played(preview))
          offer =
            preview === "video" ? "Download to watch" : "Download to listen";
        preview = null;
      }
      // An unknown type is never read, so nothing of it reaches the page.
      if (preview === null)
        return { kind: "file", node, preview, body: null, offer } as const;
      if (streamed)
        return {
          kind: "file",
          node,
          preview,
          body: address
            ? // A phone shows an empty area until a picture is asked for.
              address + (preview === "video" ? "#t=0.001" : "")
            : fileContentUrl(ctx.api, id, true),
        } as const;
      const response = await fileContent(ctx.api, id, true, signal);
      if (preview === "text") {
        const csv = !signed && isCsv(node) ? await import("./document-text.ts") : null;
        const bytes = await response.arrayBuffer();
        const text = csv ? csv.decoded(bytes) : new TextDecoder().decode(bytes);
        // A guest reads a note as typed.
        if (!signed && isNote(node)) {
          const { exact } = await import("./note-tick.ts");
          const read = exact(bytes);
          const note = await readNote(read ?? text, signal);
          const ticks = note ? await ticksOf(node, response.headers.get("etag"), read, note) : undefined;
          return { kind: "file", node, preview, body: text, note, ticks } as const;
        }
        const letter = csv?.csvOf(text, node.name) ?? null;
        return { kind: "file", node, preview, body: text, letter } as const;
      }
      if (preview === "pdf")
        return { kind: "file", node, preview, body: null, paper: await response.arrayBuffer() } as const;
      const blob = await response.blob();
      if (signal.aborted) return null;
      url = URL.createObjectURL(blob);
      return { kind: "file", node, preview, body: url } as const;
    })().then(
      (next) => {
        if (next && !signal.aborted) shown = next;
      },
      (error: unknown) => {
        if (signal.aborted) return;
        if (again) console.error(error);
        else shown = { kind: "failed", problem: toProblem(error) };
      },
    );
    return () => {
      leave.abort();
      if (url) URL.revokeObjectURL(url);
    };
  });

  const played = (preview: Preview | null): boolean =>
    preview === "audio" || preview === "video";

  /**
   * A browser reports a format it cannot decode and a server it cannot reach with the same code, so
   * one byte is asked for to tell them apart. A guest keeps the one message.
   */
  async function mediaStopped(media: HTMLMediaElement): Promise<void> {
    const at = shown;
    const code = media.error?.code;
    let lost = signed || (code !== 3 && code !== 4);
    if (!lost && code === 4)
      try {
        const response = await ctx.api.fetch(fileContentPath(id, true), {
          headers: { range: "bytes=0-0" },
          signal: ctx.signal,
        });
        lost = !response.ok;
        await response.body?.cancel();
      } catch {
        lost = true;
      }
    if (shown === at) mediaFailed = lost ? "lost" : "unplayable";
  }

  /**
   * Saves the file. A host with its own save dialog gets the id and nothing else, and no bytes
   * pass through the page; cancelling it is not an outcome. Otherwise the browser downloads the
   * file, reusing the bytes a preview already holds.
   */
  /** Opens the note that a link in this one names. */
  async function follow(from: FileNode, link: NoteLink): Promise<void> {
    try {
      if (!link.name) {
        const { goToHeading } = await import("./note-heading.ts");
        if (id === from.id) goToHeading(article, link.heading);
        return;
      }
      const { target } = await import("./note-follow.ts");
      const found = await target(ctx.api, from, link, ctx.signal);
      if (id !== from.id) return;
      if (found) ctx.navigate(`/file/${found}`);
      // The same words for a note that is missing and for one the person may not see.
      else ctx.toast(`There is no note called ${link.name} here.`);
    } catch (error) {
      if (!ctx.signal.aborted) ctx.toast(toProblem(error).title, { kind: "error" });
    }
  }

  async function download(
    node: FileNode,
    preview: Preview | null,
    held: string | null,
  ): Promise<void> {
    downloading = true;
    try {
      await ticks?.flush();
      if (ctx.objects.save) {
        const { saved } = await ctx.objects.save(node.id);
        if (saved)
          ctx.toast(
            signed
              ? "Your browser is downloading this file."
              : `Saved ${node.name}.`,
            { kind: "success" },
          );
      } else if (
        // Only bytes the page already holds; a media element's address is not for saving.
        held?.startsWith("blob:") &&
        (preview === "image" || played(preview))
      )
        saveUrl(held, node.name);
      else {
        const response = await fileContent(ctx.api, node.id, false, ctx.signal);
        const blob = await response.blob();
        saveBlob(blob, node.name);
      }
    } catch (error) {
      console.error(error);
      ctx.toast(`${node.name} could not be downloaded.`, { kind: "error" });
    } finally {
      downloading = false;
    }
  }
</script>

{#snippet backButton()}
  {#if onclose}
    <IconButton label="Close preview" icon="close" onclick={onclose} />
  {:else if back}
    {@const to = back}
    <IconButton
      label="Back"
      icon="chevron-left"
      onclick={() => {
        ctx.navigate(to);
      }}
    />
  {/if}
{/snippet}

<svelte:document
  onvisibilitychange={() => {
    // A phone may stop the app from here on without another word.
    if (document.visibilityState === "hidden") void ticks?.flush();
  }}
/>
<svelte:window
  onbeforeunload={(event: BeforeUnloadEvent) => {
    if (!ticks?.waiting) return;
    event.preventDefault();
    void ticks.flush();
  }}
/>
<div class="viewer">
  {#if shown.kind === "loading"}
    <div class="center"><Spinner label="Loading" /></div>
  {:else if shown.kind === "failed"}
    {#if back !== undefined || onclose !== undefined}
      <header class="bar">{@render backButton()}</header>
    {/if}
    <ProblemView problem={shown.problem} />
  {:else}
    {@const { node, preview, body, offer, note, letter, paper } = shown}
    {@const url = preview === "text" ? null : body}
    <header class="bar" class:many={!signed && preview === "text" && isNote(node)}>
      {@render backButton()}
      <Icon name={iconOf(node)} />
      <span class="name">{node.name}</span>
      <span class="size">{formats.size(node.size)}</span>
      {#if (note ?? letter) && preview === "text"}
        <Button
          variant="quiet"
          onclick={() => {
            source = !source;
          }}
        >
          {source ? (letter ? "Table" : "Formatted") : "Source"}
        </Button>
      {/if}
      {#if !signed && preview === "text" && isNote(node)}
        {#key node.id}
          {#await import("./NoteTools.svelte") then { default: NoteTools }}
            <NoteTools bind:this={tools} {ctx} {node} {formats} bind:mayTick before={async () => ticks?.flush()} onsaved={() => { reads += 1; }} />
          {:catch}
            <!-- Reading works without them. -->
          {/await}
        {/key}
      {/if}
      {#if !withheld(node) && !offer}
        <Button
          class="download"
          loading={downloading}
          disabled={!node.available}
          onclick={() => void download(node, preview, url)}
        >
          Download
        </Button>
      {/if}
    </header>
    <div class="body" bind:this={article}>
      {#if mediaFailed && played(preview)}
        <div class="center" role="alert">
          <div>
            {#if mediaFailed === "unplayable"}
              <p>This browser can't play this file. Download it to open it.</p>
            {:else}
              <p>This preview could not be loaded. Try again or download the file.</p>
              <Button
                class="retry-preview"
                onclick={() => {
                  mediaFailed = null;
                  mediaRetry += 1;
                }}>Retry preview</Button
              >
            {/if}
          </div>
        </div>
      {:else if note && !source}
        {#await import("./NoteView.svelte")}
          <Spinner />
        {:then { default: NoteView }}
          <NoteView
            tree={note}
            onfollow={(link: NoteLink) => void follow(node, link)}
            ticks={mayTick ? ticks : undefined}
          />
        {:catch}
          <SourceText text={body ?? ""} />
        {/await}
      {:else if letter && !source}
        {#await import("./LetterView.svelte")}
          <Spinner />
        {:then { default: LetterView }}
          <LetterView {letter} />
        {:catch}
          <p>This preview could not be loaded. Download the file to open it.</p>
        {/await}
      {:else if preview === "text"}
        <div class="text">
          {#if note === null}
            <p class="plain">This note is too long or too complex to format. This is its text as typed.</p>
          {/if}
          <SourceText text={body ?? ""} />
        </div>
      {:else if (preview === "picture" && !url) || preview === "letter"}
        <div class="center waiting">
          <Spinner />
          <p role="status">{preview === "letter" ? "Reading the text…" : "Preparing the picture…"}</p>
        </div>
      {:else if url && (preview === "image" || preview === "picture")}
        <img src={url} alt={node.name} />
      {:else if url && preview === "audio"}
        {#key mediaRetry}
          <audio
            src={url}
            controls
            preload="metadata"
            onerror={(event) => void mediaStopped(event.currentTarget as HTMLMediaElement)}
          ></audio>
        {/key}
      {:else if url && preview === "video"}
        <!-- svelte-ignore a11y_media_has_caption -->
        {#key mediaRetry}
          <video
            src={url}
            controls
            playsinline
            preload="metadata"
            onerror={(event) => void mediaStopped(event.currentTarget as HTMLMediaElement)}
          ></video>
        {/key}
      {:else if paper}
        {#await import("./PdfView.svelte")}
          <Spinner label="Loading" />
        {:then { default: PdfView }}
          <PdfView bytes={paper} />
        {:catch}
          <p class="center" role="alert">This PDF could not be shown. Download it to open it.</p>
        {/await}
      {:else}
        <div class="center">
          {#if offer}
            <EmptyState icon={iconOf(node)} title="Too large to play here">
              {#snippet actions()}
                <Button
                  variant="primary"
                  loading={downloading}
                  onclick={() => void download(node, preview, url)}
                >
                  {offer}
                </Button>
              {/snippet}
            </EmptyState>
          {:else}
          <p>
            {#if withheld(node)}
              {NOT_FROM_LINK}.
            {:else}
              {!node.available
                ? "This file is on a disk that is not available right now."
                : !signed && previewOf(node.media_type) === "pdf"
                  ? "This PDF is too large to show here. Download it to open it."
                  : "This file can't be shown here. Download it to open it."}
            {/if}
          </p>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .viewer {
    display: flex;
    flex-direction: column;
    block-size: 100%;
    background: var(--surface);
    color: var(--ink);
    container: viewer / inline-size;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
  }
  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }
  .size {
    color: var(--ink-muted);
  }
  @container viewer (inline-size < 560px) {
    /* The name keeps its line, and the buttons get one of their own. */
    .many {
      flex-wrap: wrap;
      column-gap: var(--space-1);
    }
    .many > :global(.button) {
      padding-inline: var(--space-2);
    }
    .many .name {
      flex-basis: 50%;
    }
  }
  .body {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    display: grid;
    /* The row takes the height there is, so a tall picture shrinks instead of scrolling. */
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
  }
  .text {
    place-self: stretch;
  }
  .plain {
    margin: 0;
    padding: var(--space-3) var(--space-3) 0;
    color: var(--ink-muted);
  }
  img,
  video {
    max-inline-size: 100%;
    max-block-size: 100%;
    object-fit: contain;
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-4);
    color: var(--ink-muted);
  }
  .waiting {
    align-content: center;
  }
</style>
