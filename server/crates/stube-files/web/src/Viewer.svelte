<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Icon, IconButton, ProblemView, Spinner } from "@stube/ui";
  import {
    type FileNode,
    fileContent,
    fileContentUrl,
    getNode,
    toProblem,
  } from "./api.ts";
  import { Formats, iconOf } from "./format.ts";
  import { type Preview, previewOf } from "./open.ts";
  import { saveBlob, saveUrl } from "./save.ts";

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
      };

  /**
   * Buffered previews stay bounded. Native media uses the authenticated content route, which
   * lets the browser request only the ranges needed for playback and seeking.
   */
  const LIMIT = { text: 1024 * 1024, buffered: 64 * 1024 * 1024 };
  let shown = $state.raw<Shown>({ kind: "loading" });
  let downloading = $state(false);
  let mediaFailed = $state(false);
  let mediaRetry = $state(0);

  // Each file loads afresh; leaving it cancels its requests and frees its object URL.
  $effect(() => {
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    let url: string | null = null;
    shown = { kind: "loading" };
    mediaFailed = false;
    mediaRetry = 0;
    void (async () => {
      const node = await getNode(ctx.api, id, signal);
      if (node.kind === "folder") {
        ctx.navigate(`/folder/${node.id}`, { replace: true });
        return null;
      }
      ctx.window.setTitle(node.name);
      let preview = node.available ? previewOf(node.media_type) : null;
      // Without a viewer of its own the browser would leave the frame empty.
      if (preview === "pdf" && !navigator.pdfViewerEnabled) preview = null;
      const buffered = preview !== "audio" && preview !== "video";
      const limit = preview === "text" ? LIMIT.text : LIMIT.buffered;
      if (buffered && (node.size ?? 0) > limit) preview = null;
      // An unknown type is never read, so nothing of it reaches the page.
      if (preview === null)
        return { kind: "file", node, preview, body: null } as const;
      if (preview === "audio" || preview === "video")
        return {
          kind: "file",
          node,
          preview,
          body: fileContentUrl(ctx.api, id, true),
        } as const;
      const response = await fileContent(ctx.api, id, true, signal);
      if (preview === "text")
        return {
          kind: "file",
          node,
          preview,
          body: await response.text(),
        } as const;
      let blob = await response.blob();
      if (signal.aborted) return null;
      // What is framed is typed here, never by the file or the server.
      if (preview === "pdf")
        blob = new Blob([blob], { type: "application/pdf" });
      url = URL.createObjectURL(blob);
      return { kind: "file", node, preview, body: url } as const;
    })().then(
      (next) => {
        if (next && !signal.aborted) shown = next;
      },
      (error: unknown) => {
        if (!signal.aborted)
          shown = { kind: "failed", problem: toProblem(error) };
      },
    );
    return () => {
      leave.abort();
      if (url) URL.revokeObjectURL(url);
    };
  });

  /** A page whose policy allows no frames refuses the PDF's: offer the download instead. */
  function onrefused(event: SecurityPolicyViolationEvent): void {
    if (shown.kind !== "file" || shown.preview !== "pdf") return;
    if (event.violatedDirective !== "frame-src") return;
    if (event.blockedURI.startsWith("blob"))
      shown = { ...shown, preview: null, body: null };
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
      if (ctx.objects.save) {
        const { saved } = await ctx.objects.save(node.id);
        if (saved) ctx.toast(`Saved ${node.name}.`, { kind: "success" });
      } else if (held && (preview === "image" || preview === "pdf"))
        saveUrl(held, node.name);
      else {
        const response = await fileContent(ctx.api, node.id, false, ctx.signal);
        saveBlob(await response.blob(), node.name);
      }
    } catch (error) {
      console.error(error);
      ctx.toast(`${node.name} could not be downloaded.`, { kind: "error" });
    } finally {
      downloading = false;
    }
  }
  // Svelte types no attribute for this event, so it is added by hand.
  $effect(() => {
    document.addEventListener("securitypolicyviolation", onrefused);
    return () => {
      document.removeEventListener("securitypolicyviolation", onrefused);
    };
  });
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

<div class="viewer">
  {#if shown.kind === "loading"}
    <div class="center"><Spinner label="Loading" /></div>
  {:else if shown.kind === "failed"}
    {#if back !== undefined || onclose !== undefined}
      <header class="bar">{@render backButton()}</header>
    {/if}
    <ProblemView problem={shown.problem} />
  {:else}
    {@const { node, preview, body } = shown}
    {@const url = preview === "text" ? null : body}
    <header class="bar">
      {@render backButton()}
      <Icon name={iconOf(node)} />
      <span class="name">{node.name}</span>
      <span class="size">{formats.size(node.size)}</span>
      <Button
        class="download"
        loading={downloading}
        disabled={!node.available}
        onclick={() => void download(node, preview, url)}
      >
        Download
      </Button>
    </header>
    <div class="body">
      {#if mediaFailed && (preview === "audio" || preview === "video")}
        <div class="center" role="alert">
          <div>
            <p>This preview could not be loaded. Try again or download the file.</p>
            <Button
              class="retry-preview"
              onclick={() => {
                mediaFailed = false;
                mediaRetry += 1;
              }}>Retry preview</Button
            >
          </div>
        </div>
      {:else if preview === "text"}
        <pre>{body}</pre>
      {:else if url && preview === "image"}
        <img src={url} alt={node.name} />
      {:else if url && preview === "audio"}
        {#key mediaRetry}
          <audio
            src={url}
            controls
            preload="metadata"
            onerror={() => {
              mediaFailed = true;
            }}
          ></audio>
        {/key}
      {:else if url && preview === "video"}
        <!-- svelte-ignore a11y_media_has_caption -->
        {#key mediaRetry}
          <video
            src={url}
            controls
            preload="metadata"
            onerror={() => {
              mediaFailed = true;
            }}
          ></video>
        {/key}
      {:else if url && preview === "pdf"}
        <iframe src={url} title={node.name}></iframe>
      {:else}
        <div class="center">
          <p>
            {node.available
              ? "This file can't be shown here. Download it to open it."
              : "This file is on a disk that is not available right now."}
          </p>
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
  .body {
    flex: 1;
    min-block-size: 0;
    overflow: auto;
    display: grid;
    place-items: center;
  }
  pre {
    place-self: stretch;
    margin: 0;
    padding: var(--space-3);
    white-space: pre-wrap;
    font: var(--type-code);
  }
  img,
  video {
    max-inline-size: 100%;
    max-block-size: 100%;
    object-fit: contain;
  }
  iframe {
    place-self: stretch;
    border: 0;
    inline-size: 100%;
    block-size: 100%;
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-4);
    color: var(--ink-muted);
  }
</style>
