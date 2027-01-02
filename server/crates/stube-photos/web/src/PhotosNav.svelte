<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { SectionNav } from "@stube/ui";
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

<SectionNav
  data-photos-sections
  label={texts.nav.sections}
  {sections}
  {current}
  variant="bar"
  {onselect}
>
  {#snippet mark(id: Section)}
    {#if id === "albums"}<NewCount count={news} />{/if}
  {/snippet}
</SectionNav>

<style>
  /* On the tab's corner, so that a count does not widen the tab and break the title line. */
  :global([data-photos-sections] button > .new) {
    position: absolute;
    inset-block-start: calc(-1 * var(--space-1));
    inset-inline-end: calc(-1 * var(--space-1));
  }
</style>
