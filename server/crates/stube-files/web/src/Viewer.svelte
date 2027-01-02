<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { onMount, tick } from "svelte";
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
  import type { PathLink } from "./address.ts";
  import type { Ways } from "./note-guest.ts";
  import type { NoteLink } from "./note-marks.ts";
  import type { Read, Ticks } from "./note-tick.ts";
  import type { NotePart } from "./note-tree.ts";
  import {
    isCsv,
    type Preview,
    memberPreviewOf,
    mounted,
    previewOf,
  } from "./open.ts";
  import { pictureOf } from "./previews.ts";
  import { saveBlob, saveUrl } from "./save.ts";
  import SourceText from "./SourceText.svelte";
  import { windowTexts } from "./texts/context.ts";
  import { frameTexts } from "./texts/frame.ts";
  import type { NoteTexts } from "./texts/note-en.ts";
  import { viewerTexts } from "./texts/viewer.ts";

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
  const noteTexts = windowTexts()?.note;
  const frame = frameTexts();
  const t = viewerTexts();
  /** Loaded with the first note, so that no folder waits for them. */
  const loadNoteTexts = async (): Promise<NoteTexts> =>
    noteTexts ?? (await import("./texts/note-en.ts")).note;

  const formats = $derived(
    new Formats(ctx.session.locale, ctx.session.timeZone),
  );

  let article: HTMLElement | undefined = $state();
  /** A file opens at its beginning. */
  const HERE = { heading: undefined };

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
        /** The version of the note; unset when its text would not be saved as it is. */
        readonly read?: Read | undefined;
        /** The note's checkboxes. */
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
  const withheld = (node: FileNode): boolean => signed && mounted(node);
  let shown = $state.raw<Shown>({ kind: "loading" });
  let downloading = $state(false);
  /** Why a recording stopped: a lost connection may pass, an unknown format does not. */
  let mediaFailed = $state<"lost" | "unplayable" | null>(null);
  /** The browser plays the sound of this video and cannot decode its picture, which is no error to it. */
  let soundOnly = $state(false);
  let mediaRetry = $state(0);
  /** A note's text as typed instead of formatted. */
  let source = $state(false);
  let mayEdit = $state(false);
  /** The page to write in, which takes the place of the formatted note for those who may. */
  let writing = $state.raw<{
    readonly Pane: (typeof import("./notes/NotePane.svelte"))["default"];
    readonly desk: InstanceType<(typeof import("./notes/desk.ts"))["Desk"]>;
    readonly read: Read;
  }>();
  let pane:
    | (Leaving & {
        flush: () => Promise<boolean>;
        saying: () => { words: string; loud: boolean };
      })
    | undefined = $state.raw();
  /** The note whose page to write in was asked for. */
  let prepared: string | undefined;
  $effect(() => {
    if (
      !mayEdit ||
      shown.kind !== "file" ||
      !shown.read ||
      prepared === shown.node.id
    )
      return;
    prepared = shown.node.id;
    void prepare(shown.node.id, shown.read, shown.ticks);
  });
  async function prepare(
    note: string,
    read: Read,
    ticks: Ticks | undefined,
  ): Promise<void> {
    try {
      const [{ default: Pane }, { Desk }, texts] = await Promise.all([
        import("./notes/NotePane.svelte"),
        import("./notes/desk.ts"),
        loadNoteTexts(),
        // Here before the note changes over, so that the person sees no gap.
        import("./write/Writer.svelte"),
      ]);
      // A box ticked while the editor loaded is a part of the note it starts from.
      while (ticks?.waiting) await ticks.flush();
      if (prepared !== note) return;
      const top = article?.scrollTop ?? 0;
      writing = {
        Pane,
        desk: new Desk(ctx.api, texts),
        read: ticks?.base ?? read,
      };
      await tick();
      // Somebody who read on already stays about there.
      if (top) article?.querySelector("[role=region]")?.scrollTo({ top });
    } catch (error) {
      // The note can still be read, and its boxes ticked.
      console.error(error);
    }
  }
  const ticks = $derived(shown.kind === "file" ? shown.ticks : undefined);
  export function mayLeave(): MayLeave {
    const may = pane?.mayLeave() ?? true;
    if (!ticks?.waiting) return may;
    // A save that takes longer goes on without the page.
    const slow = new Promise((resolve) => setTimeout(resolve, 1000));
    return Promise.race([ticks.flush(), slow]).then(() => may);
  }
  onMount(() =>
    ctx.window.onBeforeClose(() =>
      ticks?.waiting
        ? inTime(
            ctx,
            ticks.flush().then(() => true),
          )
        : true,
    ),
  );
  $effect(() => {
    const leaving = ticks;
    return () => void leaving?.flush();
  });

  /** The checkboxes of a note that was read whole, for the version that was read. */
  async function ticksOf(
    node: FileNode,
    read: Read,
    note: readonly NotePart[],
  ): Promise<Ticks> {
    const [{ Ticks }, texts] = await Promise.all([
      import("./note-tick.ts"),
      loadNoteTexts(),
    ]);
    return new Ticks(ctx.api, node.name, read, note, {
      texts,
      show: (base, other) => {
        if (shown.kind === "file" && shown.node.id === node.id)
          shown = {
            ...shown,
            body: base.text,
            ...(other !== undefined && { note: other }),
          };
      },
      say: (words) => {
        ctx.toast(words, { kind: "error" });
      },
    });
  }
  // Each file loads afresh; leaving it cancels its requests and frees its object URL.
  $effect(() => {
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    let url: string | null = null;
    shown = { kind: "loading" };
    writing = prepared = undefined;
    mediaFailed = null;
    soundOnly = false;
    mediaRetry = 0;
    source = false;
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
        const picture = await pictureOf(ctx.api, node, signal).catch(
          (error: unknown) => {
            // A guest gets this for a file that is only called a photo, and may still save it.
            if (
              signed &&
              error instanceof ProblemError &&
              error.type === "urn:stube:problem:not-found"
            )
              return null;
            throw error;
          },
        );
        if (signal.aborted) return null;
        if (!picture)
          return { kind: "file", node, preview: null, body: null } as const;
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
          offer = preview === "video" ? t.tooLarge.video : t.tooLarge.audio;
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
        const csv =
          !signed && isCsv(node) ? await import("./document-text.ts") : null;
        const bytes = await response.arrayBuffer();
        const text = csv ? csv.decoded(bytes) : new TextDecoder().decode(bytes);
        if (signed && isNote(node))
          return {
            kind: "file",
            node,
            preview,
            body: text,
            note: await readNote(text, signal),
          } as const;
        if (isNote(node)) {
          const { exact } = await import("./note-save.ts");
          const typed = exact(bytes);
          const etag = response.headers.get("etag");
          const read =
            etag && typed !== undefined
              ? { file: node.id, etag, text: typed }
              : undefined;
          const note = await readNote(typed ?? text, signal);
          const ticks =
            note && read ? await ticksOf(node, read, note) : undefined;
          return {
            kind: "file",
            node,
            preview,
            body: text,
            note,
            read,
            ticks,
          } as const;
        }
        const letter = csv?.csvOf(text, node.name) ?? null;
        return { kind: "file", node, preview, body: text, letter } as const;
      }
      if (preview === "pdf")
        return {
          kind: "file",
          node,
          preview,
          body: null,
          paper: await response.arrayBuffer(),
        } as const;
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
        shown = { kind: "failed", problem: toProblem(error, frame.unread) };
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

  const sized = (
    event: Event & { currentTarget: EventTarget & HTMLVideoElement },
  ): void => {
    soundOnly = event.currentTarget.videoWidth === 0;
  };

  /** What a guest can open from the links of this note; until it is known, and without it, nothing. */
  let guest = $state.raw<{
    readonly keyOf: (link: NoteLink | PathLink) => string;
    readonly ways: Ways;
  }>();
  $effect(() => {
    guest = undefined;
    if (!signed || shown.kind !== "file" || !shown.note) return;
    const { node, note } = shown;
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    void (async () => {
      const { keyOf, waysFrom } = await import("./note-guest.ts");
      const ways = await waysFrom(ctx.api, node, note, signal);
      if (!signal.aborted) guest = { keyOf, ways };
    })().catch((error: unknown) => {
      // The note can still be read.
      if (!signal.aborted) console.error(error);
    });
    return () => {
      leave.abort();
    };
  });
  const wayOf = (link: NoteLink | PathLink): string | undefined =>
    guest?.ways.get(guest.keyOf(link));
  const inNote = (link: NoteLink | PathLink): boolean =>
    !("path" in link) && !link.name;

  /** Opens the note that a link in this one names. */
  async function follow(
    from: FileNode,
    link: NoteLink | PathLink,
  ): Promise<void> {
    try {
      if (inNote(link) && !("path" in link)) {
        const { goToHeading } = await import("./note-heading.ts");
        if (id === from.id) goToHeading(article, link.heading);
        return;
      }
      if (signed) {
        const way = wayOf(link);
        if (way !== undefined) ctx.navigate(way);
        return;
      }
      const [{ target }, texts] = await Promise.all([
        import("./note-follow.ts"),
        loadNoteTexts(),
      ]);
      const found = await target(ctx.api, from, link, texts, ctx.signal);
      if (id !== from.id) return;
      if ("id" in found) ctx.navigate(`/file/${found.id}`);
      else ctx.toast(found.says);
    } catch (error) {
      if (!ctx.signal.aborted)
        ctx.toast(toProblem(error, frame.unread).title, { kind: "error" });
    }
  }

  /**
   * Saves the file. A host with its own save dialog gets the id and nothing else, and no bytes
   * pass through the page; cancelling it is not an outcome. Otherwise the browser downloads the
   * file, reusing the bytes a preview already holds.
   */
  async function download(
    node: FileNode,
    preview: Preview | null,
    held: string | null,
  ): Promise<void> {
    downloading = true;
    try {
      await ticks?.flush();
      if (pane) {
        const kept = await pane.flush();
        // The save may have put the text into a file of its own.
        if (shown.kind === "file" && shown.preview === "text")
          node = shown.node;
        if (!kept) ctx.toast(t.notInDownload(node.name));
      }
      if (ctx.objects.save) {
        const { saved } = await ctx.objects.save(node.id);
        if (saved)
          ctx.toast(signed ? frame.download.started : t.saved(node.name), {
            kind: "success",
          });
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
      ctx.toast(frame.download.failed(node.name), { kind: "error" });
    } finally {
      downloading = false;
    }
  }
</script>

{#snippet backButton()}
  {#if onclose}
    <IconButton label={t.close} icon="close" onclick={onclose} />
  {:else if back}
    {const to = $derived(back)}
    <IconButton
      label={frame.back}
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
    <div class="center"><Spinner label={frame.loading} /></div>
  {:else if shown.kind === "failed"}
    {#if back !== undefined || onclose !== undefined}
      <header class="bar">{@render backButton()}</header>
    {/if}
    <ProblemView problem={shown.problem} />
  {:else}
    {const { node, preview, body, offer, note, letter, paper } =
      $derived(shown)}
    {const saying = $derived(writing && pane?.saying())}
    {const url = $derived(preview === "text" ? null : body)}
    <header
      class={["bar", { many: preview === "text" && (letter ?? isNote(node)) }]}
    >
      {@render backButton()}
      <Icon name={iconOf(node)} />
      <span class="name">{node.name}</span>
      <!-- As in Notes: read out is only a save that was asked for, failed, or works again. -->
      <span
        class="size"
        role={saying && "status"}
        aria-live={saying && (saying.loud ? "polite" : "off")}
      >
        {saying ? saying.words : formats.size(node.size)}
      </span>
      {#if (writing ?? note ?? letter) && preview === "text"}
        <Button
          variant="quiet"
          onclick={() => {
            source = !source;
          }}
        >
          {source ? (letter ? t.table : t.formatted) : t.source}
        </Button>
      {/if}
      {#if !signed && preview === "text" && isNote(node)}
        {#key node.id}
          {#await import("./NoteTools.svelte") then { default: NoteTools }}
            <NoteTools {ctx} {node} {formats} bind:mayEdit />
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
          {t.download}
        </Button>
      {/if}
    </header>
    <div class="body" bind:this={article}>
      {#if mediaFailed && played(preview)}
        <div class="center" role="alert">
          <div>
            {#if mediaFailed === "unplayable"}
              <p>{t.stopped.unplayable}</p>
            {:else}
              <p>{t.stopped.lost}</p>
              <Button
                class="retry-preview"
                onclick={() => {
                  mediaFailed = null;
                  soundOnly = false;
                  mediaRetry += 1;
                }}
              >
                {t.stopped.again}
              </Button>
            {/if}
          </div>
        </div>
      {:else if writing}
        {const { Pane, desk, read } = $derived(writing)}
        <div class="pane">
          <Pane
            bind:this={pane}
            bind:source
            {ctx}
            {desk}
            {read}
            id={node.id}
            entry={{
              id: node.id,
              name: node.name,
              parent: node.parent ?? null,
              kind: "file",
              modified_at: "",
            }}
            folder={node.parent ?? null}
            canEdit
            spot={HERE}
            onfollow={(link: NoteLink | PathLink) => void follow(node, link)}
            onsaved={(other?: { id: string; name: string; parent: string }) => {
              // Somebody else changed the same place, and the person goes on in a file of their own.
              if (other && shown.kind === "file") {
                prepared = other.id;
                shown = { ...shown, node: { ...shown.node, ...other } };
              }
            }}
          />
        </div>
      {:else if note && !source}
        {#await import("./NoteView.svelte")}
          <Spinner />
        {:then { default: NoteView }}
          <NoteView
            tree={note}
            onfollow={(link: NoteLink | PathLink) => void follow(node, link)}
            opens={signed
              ? (link: NoteLink | PathLink) =>
                  inNote(link) || wayOf(link) !== undefined
              : undefined}
            ticks={mayEdit ? ticks : undefined}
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
          <p>{t.unread}</p>
        {/await}
      {:else if preview === "text"}
        <div class="text">
          {#if note === null}
            <p class="plain">{t.unformatted}</p>
          {/if}
          <SourceText text={body ?? ""} />
        </div>
      {:else if (preview === "picture" && !url) || preview === "letter"}
        <div class="center waiting">
          <Spinner />
          <p role="status">{preview === "letter" ? t.reading : t.preparing}</p>
        </div>
      {:else if url && (preview === "image" || preview === "picture")}
        <img src={url} alt={node.name} />
      {:else if url && preview === "audio"}
        {#key mediaRetry}
          <audio
            src={url}
            controls
            preload="metadata"
            onerror={(event) =>
              void mediaStopped(event.currentTarget as HTMLMediaElement)}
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
            onloadedmetadata={sized}
            onresize={sized}
            onerror={(event) =>
              void mediaStopped(event.currentTarget as HTMLMediaElement)}
          ></video>
        {/key}
        {#if soundOnly}
          <p class="sound-only" role="status">{t.stopped.soundOnly}</p>
        {/if}
      {:else if paper}
        {#await import("./PdfView.svelte")}
          <Spinner label={frame.loading} />
        {:then { default: PdfView }}
          <PdfView bytes={paper} />
        {:catch}
          <p class="center" role="alert">{t.pdfFailed}</p>
        {/await}
      {:else}
        <div class="center">
          {#if offer}
            <EmptyState icon={iconOf(node)} title={t.tooLarge.title}>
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
                {frame.download.notFromLink}.
              {:else}
                {!node.available
                  ? t.unavailable
                  : !signed && previewOf(node.media_type) === "pdf"
                    ? t.pdfTooLarge
                    : t.notShown}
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
  .viewer:has(:global([data-low])) > .bar {
    display: none;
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
  @container viewer (inline-size < 560px) or (inline-size < 35rem) {
    /* The name needs the room, and Details has the size. What a save says stays. */
    .size:not([role]) {
      display: none;
    }
    /* A name without room for a few letters keeps the line, and the button goes below it. */
    .bar {
      flex-wrap: wrap;
    }
    .name {
      flex-basis: 5em;
    }
    .bar:not(.many) > :global(.download) {
      margin-inline-start: auto;
    }
    /* The name keeps its line, and the buttons get one of their own, whatever the save says. */
    .many {
      gap: var(--space-1);
    }
    .many::after {
      content: "";
      order: 1;
      flex-basis: 100%;
    }
    .many > :global(.button) {
      order: 2;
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
  .body:has(> .sound-only) {
    grid-template-rows: auto auto;
    align-content: center;
  }
  .sound-only {
    margin: 0;
    padding: var(--space-4);
    color: var(--ink-muted);
    text-align: center;
  }
  .text,
  .pane {
    place-self: stretch;
  }
  .pane {
    min-block-size: 0;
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
  /* In the dark theme a grey on which both black and white lines on a transparent ground can be seen.
     It ends a pixel inside the picture, so that no line shows around one without transparent parts. */
  img {
    --ground: light-dark(transparent, #8c8c8c);
    background: linear-gradient(var(--ground), var(--ground)) center /
      calc(100% - 2px) calc(100% - 2px) no-repeat;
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
