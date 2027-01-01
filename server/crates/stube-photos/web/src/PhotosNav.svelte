<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { countNew, listEvery, LIST_PAGE } from "./albums.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import type { Section } from "./routes.ts";
  import NewCount from "./NewCount.svelte";
  import { photosTexts } from "./texts/index.ts";

  /** The tabs of a narrow window, where the title would be; a wide one has the sidebar. */
  let {
    api,
    signal,
    changes,
    current,
    people,
    map,
    onselect,
    onshown,
    news = $bindable(0),
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** Counts what may have changed the lists; they are read again when it moves. */
    changes: number;
    /** The section on screen. */
    current: Section;
    /** Whether the People screen is offered. */
    people: boolean;
    /** Whether the Map screen is offered. */
    map: boolean;
    onselect: (section: Section) => void;
    /** The tabs are on the screen. */
    onshown?: () => void;
    /** The new photos in all albums, kept by the owner while the tabs move from one title line to the other. */
    news?: number;
  } = $props();

  const texts = photosTexts();
  const sections: readonly { id: Section; label: string }[] = $derived([
    { id: "timeline", label: texts.nav.timeline },
    { id: "albums", label: texts.nav.albums },
    ...(people ? [{ id: "people" as const, label: texts.nav.people }] : []),
    ...(map ? [{ id: "map" as const, label: texts.nav.map }] : []),
  ]);

  let reads = 0;

  /** A failure keeps the last number; the albums screen says what is wrong. */
  async function read(): Promise<boolean> {
    const mine = ++reads;
    try {
      const [own, shared] = await Promise.all([
        listEvery(api, signal, "owned", LIST_PAGE),
        listEvery(api, signal, "shared", LIST_PAGE),
      ]);
      if (mine === reads) news = countNew([...own, ...shared]);
      return true;
    } catch {
      return signal.aborted;
    }
  }

  onMount(() => {
    onshown?.();
    return keepFresh(read, LIST_MS);
  });
  $effect(() => {
    if (changes >= 0) void untrack(read);
  });
</script>

<nav class="sections" data-photos-sections aria-label={texts.nav.sections}>
  {#each sections as section (section.id)}
    <button
      type="button"
      class="section"
      data-section={section.id}
      aria-current={current === section.id ? "page" : undefined}
      onclick={() => {
        onselect(section.id);
      }}
    >
      {section.label}
      {#if section.id === "albums"}<NewCount count={news} />{/if}
    </button>
  {/each}
</nav>

<style>
  .sections {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    max-inline-size: 100%;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
  }
  .section {
    min-height: var(--touch-target);
    padding: 0 var(--space-2);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    white-space: nowrap;
    cursor: pointer;
  }
  .section {
    position: relative;
  }
  /* On the tab's corner, so that a count does not widen the tab and break the title line. */
  .section :global(.new) {
    position: absolute;
    inset-block-start: calc(-1 * var(--space-1));
    inset-inline-end: calc(-1 * var(--space-1));
  }
  .section:hover {
    color: var(--ink);
  }
  .section:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .section[aria-current="page"] {
    border-color: var(--line-strong);
    background: var(--surface-raised);
    color: var(--ink);
  }
</style>
