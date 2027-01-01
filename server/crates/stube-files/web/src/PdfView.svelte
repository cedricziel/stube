<script lang="ts">
  import { Button, IconButton, Spinner, Toolbar } from "@stube/ui";
  import PdfPage from "./PdfPage.svelte";
  import { type Paper, PdfError, type PdfTrouble, openPdf } from "./pdf.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { paperTexts } from "./texts/paper.ts";

  /** The pages of a PDF under each other. Only those near the view are drawn and kept. */
  let { bytes }: { bytes: ArrayBuffer } = $props();

  const t = paperTexts();
  const frame = frameTexts();
  const ZOOMS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4];
  const GAP = 12;
  /** Pixels of all drawn pages together, four bytes each: a phone ends a page that keeps many more. */
  const MOST_DRAWN = 24_000_000;
  const MOST_PAGE = 8_000_000;

  let paper = $state.raw<Paper>();
  let trouble = $state<PdfTrouble>();
  let ending = new AbortController();

  $effect(() => {
    const ends = new AbortController();
    ending = ends;
    openPdf(bytes, ends.signal).then(
      (opened) => {
        if (ends.signal.aborted) return;
        ratios = Array.from({ length: opened.pages }, () => opened.ratio);
        paper = opened;
      },
      (error: unknown) => {
        if (!ends.signal.aborted)
          trouble = error instanceof PdfError ? error.trouble : "broken";
      },
    );
    return () => {
      ends.abort();
    };
  });

  /** One page kept the reader busy for too long, and every other page waits behind it. */
  function slow(): void {
    trouble = "slow";
    ending.abort();
  }

  let view: HTMLElement | undefined = $state();
  let wide = $state(0);
  let tall = $state(0);
  let zoom = $state(1);
  let ratios = $state.raw<readonly number[]>([]);
  let said = $state("");

  const width = $derived(Math.max(0, Math.floor((wide - 2 * GAP) * zoom)));
  /** Where each page starts, and the end of the last. */
  const tops = $derived.by(() => {
    let at = GAP;
    return [
      ...ratios.map((ratio) => {
        const top = at;
        at += width * ratio + GAP;
        return top;
      }),
      at,
    ];
  });
  /** The page that `at` falls on. */
  function pageAt(at: number): number {
    let low = 0;
    let high = ratios.length - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if ((tops[middle] ?? 0) <= at) low = middle;
      else high = middle - 1;
    }
    return low;
  }
  /** The place read, as a page and a part of it, which a new size or a learned page height keeps. */
  let place = $state.raw<{ readonly page: number; readonly part: number }>();
  const scrolled = $derived.by(() => {
    if (!place) return 0;
    const top = tops[place.page] ?? 0;
    return top + place.part * ((tops[place.page + 1] ?? top) - top);
  });
  /** The page turned to, until the person scrolls: a short one never gets to the middle of the view. */
  let turned = $state<number>();
  let landed = 0;
  const current = $derived(turned ?? pageAt(scrolled + tall / 2));
  const near = $derived.by(() => {
    const first = pageAt(scrolled - tall / 2);
    const last = pageAt(scrolled + tall * 1.5);
    return Array.from({ length: last - first + 1 }, (_, at) => first + at);
  });
  const room = $derived(Math.min(MOST_PAGE, MOST_DRAWN / near.length));

  function onscroll(): void {
    if (!view) return;
    const at = view.scrollTop;
    if (Math.abs(at - landed) > 1) turned = undefined;
    const page = pageAt(at);
    const top = tops[page] ?? 0;
    place = { page, part: (at - top) / ((tops[page + 1] ?? top + 1) - top) };
  }
  $effect(() => {
    if (!view || !place || Math.abs(view.scrollTop - scrolled) <= 1) return;
    view.scrollTop = scrolled;
    landed = view.scrollTop;
  });

  function learn(page: number, ratio: number): void {
    if (Math.abs((ratios[page] ?? 0) - ratio) > 0.001)
      ratios = ratios.map((known, at) => (at === page ? ratio : known));
  }

  function turn(by: number): void {
    const page = Math.min(ratios.length - 1, Math.max(0, current + by));
    if (!view) return;
    view.scrollTop = (tops[page] ?? 0) - GAP;
    landed = view.scrollTop;
    turned = page;
    said = t.page(page + 1, ratios.length);
  }

  function resize(to: number): void {
    if (!view) return;
    const middle = (view.scrollLeft + wide / 2) / view.scrollWidth;
    zoom = to;
    said = t.zoomed(Math.round(to * 100));
    requestAnimationFrame(() => {
      if (view) view.scrollLeft = middle * view.scrollWidth - wide / 2;
    });
  }
  const step = (by: number): number | undefined =>
    ZOOMS[ZOOMS.indexOf(zoom) + by];

  function onkeydown(event: KeyboardEvent): void {
    // Escape closes the question where a link leads, and not the preview with it.
    if (event.key === "Escape" && view?.querySelector(":popover-open"))
      event.stopPropagation();
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const to =
      event.key === "+" || event.key === "="
        ? step(1)
        : event.key === "-"
          ? step(-1)
          : event.key === "0"
            ? 1
            : undefined;
    if (to !== undefined) resize(to);
  }

  /** Keys scroll the pages at once, or close the preview once the pages are gone, unless the person is somewhere else by now. */
  function takeFocus(el: HTMLElement): void {
    const root = el.getRootNode() as Document | ShadowRoot;
    if (!root.activeElement || root.activeElement.contains(el))
      el.focus({ preventScroll: true });
  }
</script>

{#if trouble}
  <div class="center">
    <p role="alert" tabindex="-1" {@attach takeFocus}>{t.trouble[trouble]}</p>
  </div>
{:else if !paper}
  <div class="center"><Spinner label={frame.loading} /></div>
{:else}
  <div class="pdf">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="view"
      role="region"
      aria-label={t.pages}
      tabindex="0"
      bind:this={view}
      bind:clientWidth={wide}
      bind:clientHeight={tall}
      {onscroll}
      {onkeydown}
      {@attach takeFocus}
    >
      <div
        class="pages"
        style:block-size="{tops.at(-1)}px"
        style:inline-size="{width + 2 * GAP}px"
      >
        {#each near as page (page)}
          <PdfPage
            {paper}
            number={page + 1}
            top={tops[page] ?? 0}
            {width}
            height={width * (ratios[page] ?? 1)}
            {room}
            onratio={(ratio: number) => {
              learn(page, ratio);
            }}
            onslow={slow}
          />
        {/each}
      </div>
    </div>
    <div class="tools">
      <Toolbar label={t.tools}>
        <IconButton
          label={t.previous}
          icon="chevron-up"
          disabled={current === 0}
          onclick={() => {
            turn(-1);
          }}
        />
        <span class="count">{t.page(current + 1, paper.pages)}</span>
        <IconButton
          label={t.next}
          icon="chevron-down"
          disabled={current === paper.pages - 1}
          onclick={() => {
            turn(1);
          }}
        />
        <span class="space"></span>
        <IconButton
          label={t.smaller}
          icon="minimize"
          disabled={step(-1) === undefined}
          onclick={() => {
            resize(step(-1) ?? zoom);
          }}
        />
        <Button
          variant="quiet"
          size="sm"
          aria-label={t.fit(Math.round(zoom * 100))}
          onclick={() => {
            resize(1);
          }}
        >
          {t.percent(Math.round(zoom * 100))}
        </Button>
        <IconButton
          label={t.larger}
          icon="plus"
          disabled={step(1) === undefined}
          onclick={() => {
            resize(step(1) ?? zoom);
          }}
        />
      </Toolbar>
      <span class="spoken" role="status">{said}</span>
    </div>
  </div>
{/if}

<style>
  .pdf {
    place-self: stretch;
    display: grid;
    grid-template: minmax(0, 1fr) auto / minmax(0, 1fr);
    min-block-size: 0;
  }
  .view {
    overflow: auto;
    overflow-anchor: none;
    scrollbar-gutter: stable;
    background: var(--surface-sunken);
  }
  .view:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .pages {
    position: relative;
    margin-inline: auto;
  }
  .tools {
    position: relative;
    padding: var(--space-1) var(--space-3);
    border-block-start: 1px solid var(--line);
  }
  .count {
    color: var(--ink-muted);
    font: var(--type-label);
    white-space: nowrap;
  }
  .space {
    flex: 1;
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-4);
    color: var(--ink-muted);
  }
  .spoken {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
