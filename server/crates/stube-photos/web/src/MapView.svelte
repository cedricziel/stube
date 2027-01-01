<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import type { ApiAccess, ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    focusedElement,
    IconButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { readProblem } from "./albums.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import {
    clusterUrl,
    listClusters,
    loadWorld,
    placeName,
    type Cluster,
  } from "./map.ts";
  import {
    closestExtent,
    fitting,
    leastZoom,
    MAX_ZOOM,
    moved,
    onScreen,
    parseArea,
    project,
    question,
    settle,
    zoomed,
    type Spot,
    type View,
  } from "./mercator.ts";
  import { photosTexts } from "./texts/index.ts";
  import { mapTexts } from "./texts/map-en.ts";
  import { paint, type World } from "./world.ts";

  /** Where the photos were taken, on a map of the world. */
  let {
    api,
    signal,
    view = $bindable(),
    onopen,
    tabs,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** What the map shows, kept by the owner while a photo or an area is open. */
    view: View | undefined;
    /** Opens the photos of an area. */
    onopen: (area: string) => void;
    /** On a phone, the tabs that stand where the title would. */
    tabs?: Snippet | undefined;
  } = $props();

  const texts = mapTexts();
  const uid = $props.id();
  const { locale } = photosTexts();
  const german = locale?.startsWith("de") ?? false;
  const number = new Intl.NumberFormat(locale);
  /** Half a picture and its edge, in pixels. */
  const REACH = 26;
  /** How far the count stands out of its corner. */
  const BADGE = 8;
  /** A cluster whose photos lie closer together than this at the closest zoom is not split. */
  const TOGETHER = 160;
  /** A pointer that moves less than this clicks. */
  const STILL = 4;
  /** How far an arrow key moves the map. */
  const STEP = 96;

  let section: HTMLElement | undefined = $state();
  let map: HTMLElement | undefined = $state();
  let canvas: HTMLCanvasElement | undefined = $state();
  let width = $state(0);
  let height = $state(0);
  const size = $derived({ width, height });

  let world: World | undefined = $state.raw();
  let clusters: readonly Cluster[] | null = $state.raw(null);
  let problem: ProblemError | null = $state.raw(null);
  /** The clusters on the screen are those of an earlier view. */
  let stale = $state(false);
  let reads = 0;
  /** What the clusters on the screen answer. */
  let answered = "";

  /** Starts with the whole world, where the most photos were taken in its middle. */
  async function start(): Promise<void> {
    const mine = ++reads;
    problem = null;
    try {
      const [drawn, all] = await Promise.all([
        loadWorld(api, signal),
        // A view that was left asks for what it shows itself.
        view
          ? []
          : listClusters(api, { bbox: "-180,-90,180,90", zoom: 0 }, signal),
      ]);
      if (mine !== reads) return;
      world = drawn;
      const most = all[0];
      if (most) view ??= { ...project(most.longitude, most.latitude), zoom: 0 };
      clusters = all;
      await takeFocus();
    } catch (error) {
      if (!signal.aborted && mine === reads)
        problem = readProblem(error, texts.failed);
    }
  }

  /** Reads the clusters of the view; `false` when that failed. */
  async function read(again = false): Promise<boolean> {
    if (!view || !width || !height) return true;
    const asked = question(view, size);
    const key = `${asked.bbox} ${String(asked.zoom)}`;
    if (key === answered && !again) {
      // An answer still on its way is for a view that was left.
      reads += 1;
      return true;
    }
    const mine = ++reads;
    try {
      const now = await listClusters(api, asked, signal);
      if (mine !== reads) return true;
      clusters = now;
      answered = key;
      stale = false;
      return true;
    } catch {
      if (signal.aborted || mine !== reads) return true;
      stale = true;
      return false;
    }
  }

  const empty = $derived.by(() => clusters?.length === 0 && !view);

  // The map follows the hand at once, and its photos come when it rests.
  let soon: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    if (!world || !view || !width || !height) return;
    clearTimeout(soon);
    soon = setTimeout(() => void read(), answered ? 250 : 0);
    return () => {
      clearTimeout(soon);
    };
  });
  // Another size may not show what the view says.
  $effect(() => {
    if (!width || !height) return;
    const now = size;
    untrack(() => {
      if (view) view = settle(view, now);
    });
  });

  const marks = $derived.by(() => {
    if (!view || !width || !height) return [];
    const at = view;
    return (clusters ?? [])
      .map((cluster) => ({
        cluster,
        ...onScreen(project(cluster.longitude, cluster.latitude), at, size),
      }))
      .filter(
        ({ left, top }) =>
          left > -REACH &&
          left < width + REACH &&
          top > -REACH &&
          top < height + REACH,
      );
  });

  /** Counts changes of the theme, whose colours the canvas took when it was drawn. */
  let themes = $state(0);
  $effect(() => {
    const context = canvas?.getContext("2d");
    if (!canvas || !context || !world || !view || !width || !height) return;
    if (themes < 0) return;
    const density = window.devicePixelRatio;
    canvas.width = Math.round(width * density);
    canvas.height = Math.round(height * density);
    const style = getComputedStyle(canvas);
    const colour = (name: string): string => style.getPropertyValue(name);
    paint(context, world, {
      view,
      size,
      density,
      german,
      taken: marks.map(({ left, top }) => ({
        left: left - REACH,
        right: left + REACH + BADGE,
        top: top - REACH - BADGE,
        bottom: top + REACH,
      })),
      colours: {
        sea: colour("--surface-sunken"),
        land: colour("--surface-raised"),
        line: colour("--line-strong"),
        name: colour("--ink-muted"),
      },
      font: style.font,
    });
  });

  /** Whether the person wants less motion, by the setting of Stube or of their system. */
  const still = (): boolean =>
    document.documentElement.dataset["motion"] === "reduce" ||
    matchMedia("(prefers-reduced-motion: reduce)").matches;
  let frame = 0;
  /** Goes to another view, in a moment unless the person wants less motion. */
  function go(to: View): void {
    cancelAnimationFrame(frame);
    const from = view;
    if (!from || still()) {
      view = to;
      return;
    }
    const began = performance.now();
    const across = ((((to.x - from.x + 0.5) % 1) + 1) % 1) - 0.5;
    const step = (now: number): void => {
      const done = Math.min(1, Math.max(0, (now - began) / 320));
      const eased = 1 - (1 - done) ** 3;
      view =
        done === 1
          ? to
          : settle(
              {
                x: from.x + across * eased,
                y: from.y + (to.y - from.y) * eased,
                zoom: from.zoom + (to.zoom - from.zoom) * eased,
              },
              size,
            );
      if (done < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
  }
  /** Takes a view at once, in place of one that the map was on its way to. */
  function take(next: View): void {
    cancelAnimationFrame(frame);
    view = next;
  }

  const zoomBy = (steps: number): void => {
    if (view) go(zoomed(view, size, steps));
  };

  function choose({ area, count }: Cluster): void {
    const box = parseArea(area);
    if (!view || !box) return;
    const to = fitting(box, size);
    if (
      count === 1 ||
      closestExtent(box) < TOGETHER ||
      to.zoom <= view.zoom + 0.1
    ) {
      onopen(area);
      return;
    }
    // The picture goes as the map comes closer, and the keys go on moving the map.
    map?.focus();
    go(to);
  }

  /** The pointers that are down on the map. */
  let down: readonly (Spot & { readonly id: number })[] = [];
  /** The pointers moved the map, so what they let go of was not clicked. */
  let dragged = false;
  let pressed: Spot = { x: 0, y: 0 };

  const middleOf = (spots: readonly Spot[]): Spot => ({
    x: spots.reduce((sum, { x }) => sum + x, 0) / spots.length,
    y: spots.reduce((sum, { y }) => sum + y, 0) / spots.length,
  });
  const apart = ([one, other]: readonly Spot[]): number =>
    one && other ? Math.hypot(one.x - other.x, one.y - other.y) : 0;

  function press(event: PointerEvent): void {
    if (event.pointerType === "mouse" && event.button !== 0) return;
    if (down.length === 0) {
      dragged = false;
      pressed = { x: event.clientX, y: event.clientY };
    }
    down = [
      ...down,
      { id: event.pointerId, x: event.clientX, y: event.clientY },
    ];
  }

  function drag(event: PointerEvent): void {
    const id = event.pointerId;
    if (!down.some((spot) => spot.id === id) || !view || !map) return;
    if (event.buttons === 0) {
      // Let go outside the window, where nothing told the map.
      release(event);
      return;
    }
    const at = { x: event.clientX, y: event.clientY };
    if (
      !dragged &&
      down.length === 1 &&
      Math.hypot(at.x - pressed.x, at.y - pressed.y) < STILL
    )
      return;
    dragged = true;
    // Not before: a captured pointer would take the click away from the cluster under it.
    if (!map.hasPointerCapture(id)) map.setPointerCapture(id);
    const before = down;
    const after = down.map((spot) => (spot.id === id ? { id, ...at } : spot));
    down = after;
    const [from, to] = [middleOf(before), middleOf(after)];
    let next = moved(view, size, { x: to.x - from.x, y: to.y - from.y });
    if (apart(before) > 0 && apart(after) > 0) {
      const box = map.getBoundingClientRect();
      next = zoomed(next, size, Math.log2(apart(after) / apart(before)), {
        x: to.x - box.left - width / 2,
        y: to.y - box.top - height / 2,
      });
    }
    take(next);
  }

  const release = (event: PointerEvent): void => {
    down = down.filter(({ id }) => id !== event.pointerId);
  };

  function wheel(event: WheelEvent): void {
    if (!view || !map) return;
    event.preventDefault();
    const box = map.getBoundingClientRect();
    // Lines and pages are counted in other units; a pinch on a touchpad comes with `ctrlKey`.
    const pixels = event.deltaY * (event.deltaMode === 0 ? 1 : 32);
    const steps = -pixels * (event.ctrlKey ? 0.01 : 0.003);
    take(
      zoomed(view, size, Math.min(1, Math.max(-1, steps)), {
        x: event.clientX - box.left - width / 2,
        y: event.clientY - box.top - height / 2,
      }),
    );
  }

  const ARROWS: Readonly<Record<string, Spot>> = {
    ArrowLeft: { x: STEP, y: 0 },
    ArrowRight: { x: -STEP, y: 0 },
    ArrowUp: { x: 0, y: STEP },
    ArrowDown: { x: 0, y: -STEP },
  };
  function key(event: KeyboardEvent): void {
    if (!view || event.ctrlKey || event.metaKey || event.altKey) return;
    const by = ARROWS[event.key];
    if (by) take(moved(view, size, by));
    else if (event.key === "+" || event.key === "=") zoomBy(1);
    else if (event.key === "-") zoomBy(-1);
    else return;
    event.preventDefault();
  }

  /** The title, unless the focus is somewhere on purpose. */
  async function takeFocus(): Promise<void> {
    await tick();
    const at = focusedElement();
    if (!at || at === document.body)
      section?.querySelector<HTMLElement>("[data-map-heading]")?.focus();
  }

  onMount(() => {
    void start();
    const stop = keepFresh(() => read(true), LIST_MS);
    const recolour = (): void => {
      themes += 1;
    };
    const watcher = new MutationObserver(recolour);
    watcher.observe(document.documentElement, { attributes: true });
    const dark = matchMedia("(prefers-color-scheme: dark)");
    dark.addEventListener("change", recolour);
    return () => {
      stop();
      cancelAnimationFrame(frame);
      watcher.disconnect();
      dark.removeEventListener("change", recolour);
    };
  });
</script>

<section
  class="screen"
  bind:this={section}
  aria-busy={!clusters && !problem ? "true" : undefined}
>
  <header class={{ phone: tabs !== undefined }}>
    {@render tabs?.()}
    <h1 data-map-heading class={{ unseen: tabs !== undefined }} tabindex="-1">
      {texts.title}
    </h1>
  </header>
  {#if problem}
    <div class="state">
      <ProblemView
        {problem}
        onretry={() => {
          void start();
        }}
      />
    </div>
  {:else if !world || !clusters}
    <div class="state"><Spinner label={texts.loading} /></div>
  {:else if empty}
    <div class="state">
      <EmptyState
        icon="map"
        title={texts.none.title}
        description={texts.none.description}
      />
    </div>
  {:else}
    <div class="frame">
      <!-- The keys move it, as its description says, so it takes the focus and the events. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="map"
        bind:this={map}
        bind:clientWidth={width}
        bind:clientHeight={height}
        role="application"
        aria-label={texts.map}
        aria-describedby="{uid}-keys"
        tabindex="0"
        onkeydown={key}
        onwheel={wheel}
        onpointerdown={press}
        onpointermove={drag}
        onpointerup={release}
        onpointercancel={release}
        onclickcapture={(event) => {
          if (!dragged) return;
          dragged = false;
          event.preventDefault();
          event.stopPropagation();
        }}
      >
        <canvas bind:this={canvas} aria-hidden="true"></canvas>
        {#each marks as { cluster, left, top }, index (cluster.cover.id)}
          {const label = $derived(
            texts.cluster(
              placeName(cluster) ?? texts.somewhere,
              cluster.count,
              number.format(cluster.count),
            ),
          )}
          <button
            type="button"
            class="cluster"
            aria-label={label}
            title={label}
            style:translate="calc({left}px - 50%) calc({top}px - 50%)"
            style:z-index={marks.length - index}
            onclick={() => {
              choose(cluster);
            }}
          >
            <img
              src={clusterUrl(api, cluster)}
              alt=""
              draggable="false"
              onerror={(event) => {
                // The plain tile stays, as in the timeline.
                (event.currentTarget as HTMLElement).hidden = true;
              }}
            />
            {#if cluster.count > 1}
              <span class="count">{number.format(cluster.count)}</span>
            {/if}
          </button>
        {/each}
      </div>
      <p class="unseen" id="{uid}-keys">{texts.keys}</p>
      <div class="controls">
        <IconButton
          icon="plus"
          label={texts.zoomIn}
          disabled={view !== undefined && view.zoom >= MAX_ZOOM}
          onclick={() => {
            zoomBy(1);
          }}
        />
        <IconButton
          icon="minimize"
          label={texts.zoomOut}
          disabled={view !== undefined && view.zoom <= leastZoom(size)}
          onclick={() => {
            zoomBy(-1);
          }}
        />
        <IconButton
          icon="map"
          label={texts.world}
          disabled={view !== undefined && view.zoom <= leastZoom(size)}
          onclick={() => {
            if (view) go(settle({ ...view, zoom: 0 }, size));
          }}
        />
      </div>
      {#if stale}
        <div class="stale" role="alert">
          <span>{texts.stale}</span>
          <Button onclick={() => void read(true)}>{texts.again}</Button>
        </div>
      {/if}
      <p class="credit">{texts.credit}</p>
    </div>
  {/if}
</section>

<style>
  .screen {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
  }
  header {
    box-sizing: border-box;
    display: flex;
    flex: none;
    align-items: center;
    min-block-size: calc(var(--space-12) + var(--space-2));
    padding: var(--space-2) var(--space-6);
    border-block-end: 1px solid var(--line);
  }
  header.phone {
    min-block-size: 0;
    padding: var(--space-1) var(--space-3);
  }
  h1 {
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  h1:focus {
    outline: none;
  }
  h1:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  .unseen {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .state {
    display: grid;
    flex: 1;
    place-items: center;
  }
  .frame {
    position: relative;
    flex: 1;
    min-block-size: 0;
  }
  .map {
    position: absolute;
    inset: 0;
    /* Not "hidden", which would still scroll to a picture that takes the focus at the edge. */
    overflow: clip;
    isolation: isolate;
    background: var(--surface-sunken);
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .map:active {
    cursor: grabbing;
  }
  .map:focus {
    outline: none;
  }
  .map:focus-visible::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: var(--layer-menu);
    box-shadow: inset var(--focus-ring);
    pointer-events: none;
  }
  canvas {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .cluster {
    position: absolute;
    inset-block-start: 0;
    left: 0;
    inline-size: var(--space-12);
    block-size: var(--space-12);
    padding: 0;
    border: 2px solid var(--surface-raised);
    border-radius: var(--radius-md);
    background: var(--surface-hover);
    box-shadow: var(--shadow-rest);
    cursor: pointer;
  }
  .cluster:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .cluster img {
    display: block;
    inline-size: 100%;
    block-size: 100%;
    border-radius: var(--radius-sm);
    object-fit: cover;
  }
  .cluster :global(img[hidden]) {
    display: none;
  }
  .count {
    position: absolute;
    inset-block-start: calc(-1 * var(--space-2));
    inset-inline-end: calc(-1 * var(--space-2));
    padding: 0 var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent);
    color: var(--on-accent);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    font-variant-numeric: tabular-nums;
  }
  .controls {
    position: absolute;
    inset-block-start: var(--space-3);
    inset-inline-end: var(--space-3);
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
  }
  .stale {
    position: absolute;
    inset-block-start: var(--space-3);
    inset-inline-start: var(--space-3);
    display: flex;
    gap: var(--space-3);
    align-items: center;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .credit {
    position: absolute;
    inset-block-end: 0;
    inset-inline-end: 0;
    margin: 0;
    padding: var(--space-1) var(--space-2);
    background: var(--surface-raised);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    pointer-events: none;
  }
</style>
