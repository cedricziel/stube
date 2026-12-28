<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { countNew, listEvery, LIST_PAGE } from "./albums.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import NewCount from "./NewCount.svelte";

  /** The tab bar below the content of a narrow window; a wide one has the sidebar. */
  let {
    api,
    signal,
    changes,
    current,
    onselect,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** Counts what may have changed the lists; they are read again when it moves. */
    changes: number;
    /** The section on screen. */
    current: "timeline" | "albums";
    onselect: (section: "timeline" | "albums") => void;
  } = $props();

  const sections = [
    { id: "timeline", label: "Timeline" },
    { id: "albums", label: "Albums" },
  ] as const;

  let news = $state(0);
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

  onMount(() => keepFresh(read, LIST_MS));
  $effect(() => {
    if (changes >= 0) void untrack(read);
  });
</script>

<nav class="sections" aria-label="Photos sections">
  {#each sections as section (section.id)}
    <button
      type="button"
      class="section"
      data-section={section.id}
      aria-current={current === section.id ? "page" : undefined}
      onclick={() => {
        onselect(section.id);
      }}
      >{section.label} {#if section.id === "albums"}<NewCount count={news} />{/if}</button
    >
  {/each}
</nav>

<style>
  /* A row of its own below the content, so it covers neither the grid's last row nor the scrubber. */
  .sections {
    display: flex;
    flex: none;
    border-top: 1px solid var(--line);
  }
  .section {
    flex: 1;
    height: var(--touch-target);
    padding: 0 var(--space-4);
    border: 0;
    border-top: 2px solid transparent;
    background: none;
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    cursor: pointer;
  }
  .section:hover {
    color: var(--ink);
  }
  .section:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .section[aria-current="page"] {
    border-top-color: var(--accent);
    color: var(--ink);
  }
</style>
