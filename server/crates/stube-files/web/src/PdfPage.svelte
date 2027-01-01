<script lang="ts">
  import { untrack } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { Popover, Spinner } from "@stube/ui";
  import {
    type Paper,
    PdfError,
    type PdfLink,
    drawPage,
    freeCanvas,
    layText,
    linksOf,
  } from "./pdf.ts";
  import { paperTexts } from "./texts/paper.ts";

  /** One page of a PDF: its picture, its words over it and its links. It frees them when it leaves. */
  let {
    paper,
    number,
    top,
    width,
    height,
    room,
    onratio,
    onslow,
  }: {
    paper: Paper;
    number: number;
    top: number;
    width: number;
    height: number;
    /** The most pixels its picture may have. */
    room: number;
    onratio: (ratio: number) => void;
    onslow: () => void;
  } = $props();

  const t = paperTexts();
  /** A page scrolled past in less than this is never read. */
  const PASSING = 80;

  let page = $state.raw<Awaited<ReturnType<Paper["page"]>>>();
  let sheet: HTMLElement | undefined = $state();
  let words: HTMLElement | undefined = $state();
  let links = $state.raw<readonly PdfLink[]>([]);
  let scale = $state(1);
  let phase = $state<"waiting" | "drawn" | "failed">("waiting");
  let wordless = $state(false);

  function failed(error: unknown, signal: AbortSignal): void {
    if (signal.aborted) return;
    if (error instanceof PdfError && error.trouble === "slow") onslow();
    else phase = "failed";
  }

  $effect(() => {
    const leave = new AbortController();
    const { signal } = leave;
    const from = paper;
    const at = number;
    const layer = words;
    let read: typeof page;
    const timer = setTimeout(() => {
      void (async () => {
        read = await from.page(at);
        if (signal.aborted) return;
        const size = read.getViewport({ scale: 1 });
        scale = size.width;
        onratio(size.height / size.width);
        page = read;
        links = await linksOf(read);
        if (layer) wordless = !(await layText(read, layer, signal));
      })().catch((error: unknown) => {
        failed(error, signal);
      });
    }, PASSING);
    return () => {
      clearTimeout(timer);
      leave.abort();
      read?.cleanup();
    };
  });

  let canvas: HTMLCanvasElement | undefined;
  $effect(() => {
    const from = page;
    const into = sheet;
    const wide = width;
    // How many pages share the room changes while scrolling, which is no reason to draw again.
    const most = untrack(() => room);
    if (!from || !into || wide <= 0) return;
    const leave = new AbortController();
    // While the size changes, the picture there is stretches.
    const timer = setTimeout(
      () => {
        drawPage(from, wide, most, leave.signal).then(
          (drawn) => {
            if (leave.signal.aborted) {
              freeCanvas(drawn);
              return;
            }
            into.replaceChildren(drawn);
            if (canvas) freeCanvas(canvas);
            canvas = drawn;
            phase = "drawn";
          },
          (error: unknown) => {
            failed(error, leave.signal);
          },
        );
      },
      canvas ? PASSING : 0,
    );
    return () => {
      clearTimeout(timer);
      leave.abort();
    };
  });
  $effect(() => () => {
    if (canvas) freeCanvas(canvas);
  });
</script>

<section
  aria-label={(wordless ? t.wordless : t.page)(number, paper.pages)}
  aria-busy={phase === "waiting"}
  style:top="{top}px"
  style:inline-size="{width}px"
  style:block-size="{height}px"
  style:--total-scale-factor={width / scale}
>
  <div class="sheet" aria-hidden="true" bind:this={sheet}></div>
  <div class="words" bind:this={words}></div>
  {#each links as link, at (at)}
    <Popover title={t.linkTo(link.says)}>
      {#snippet trigger(props: HTMLButtonAttributes)}
        <button
          {...props}
          type="button"
          class="link"
          aria-label={t.linkTo(link.says)}
          style="{props.style ??
            ''};left:{link.left}%;top:{link.top}%;width:{link.width}%;height:{link.height}%"
        ></button>
      {/snippet}
      <a href={link.href} target="_blank" rel="noopener noreferrer">
        {t.open(link.says)}
      </a>
    </Popover>
  {/each}
  {#if phase === "waiting"}
    <div class="over">
      <div class="says"><Spinner label={t.loadingPage(number)} /></div>
    </div>
  {:else if phase === "failed"}
    <div class="over"><p class="says">{t.pageFailed}</p></div>
  {/if}
</section>

<style>
  section {
    position: absolute;
    inset-inline: 0;
    margin-inline: auto;
    /* Paper stays white in the dark theme. Whatever a page holds is drawn inside its own box. */
    contain: strict;
    color-scheme: only light;
    background: white;
    box-shadow: var(--shadow-rest);
  }
  .sheet,
  .sheet :global(canvas) {
    display: block;
    inline-size: 100%;
    block-size: 100%;
  }
  .over {
    position: absolute;
    inset: 0;
    padding: var(--space-4);
    pointer-events: none;
  }
  /* A page is often taller, and zoomed in wider, than the view: this stays in the part in view. */
  .says {
    position: sticky;
    inset-block-start: 40%;
    inset-inline: var(--space-4);
    inline-size: fit-content;
    margin: 0 auto;
    color: black;
  }
  .link {
    position: absolute;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: none;
    cursor: pointer;
  }
  .link:hover {
    outline: 1px solid var(--accent);
  }
  .link:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  a {
    color: var(--accent);
    overflow-wrap: anywhere;
  }
  /* The rules of PDF.js for its text layer, which places each piece in percent of the page. */
  .words {
    --scale-round-x: 1px;
    --scale-round-y: 1px;
    --min-font-size: 1;
    position: absolute;
    inset: 0;
    overflow: clip;
    line-height: 1;
    text-align: initial;
    text-size-adjust: none;
    transform-origin: 0 0;
  }
  .words:global([data-main-rotation="90"]) {
    transform: rotate(90deg) translateY(-100%);
  }
  .words:global([data-main-rotation="180"]) {
    transform: rotate(180deg) translate(-100%, -100%);
  }
  .words:global([data-main-rotation="270"]) {
    transform: rotate(270deg) translateX(-100%);
  }
  .words :global(:is(span, br)) {
    position: absolute;
    color: transparent;
    white-space: pre;
    cursor: text;
    transform-origin: 0 0;
    user-select: text;
  }
  .words :global(span) {
    --font-height: 0;
    --scale-x: 1;
    --rotate: 0deg;
    font-size: calc(
      var(--total-scale-factor) * var(--min-font-size) * var(--font-height)
    );
    transform: rotate(var(--rotate)) scaleX(var(--scale-x))
      scale(calc(1 / var(--min-font-size)));
  }
  .words :global(::selection) {
    color: transparent;
    background: color-mix(in srgb, var(--accent), transparent 60%);
  }
</style>
