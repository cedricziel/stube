<script lang="ts">
  import { onMount } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import type { ProblemError } from "@stube/sdk";
  import { Button, EmptyState, ProblemView, Spinner } from "@stube/ui";
  import { listAlbums, newLabel, readProblem, sharedCaption, stamp, type AlbumSummary } from "./albums.ts";
  import AlbumGrid from "./AlbumGrid.svelte";
  import { memberNames } from "./members.ts";

  /** The albums other people of the household share with the member. */
  let {
    api,
    signal,
    onopen,
    seenAt,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    onopen: (id: string) => void;
    /** When the member saw an album, on the clock of `stamp`: a list read before that is behind. */
    seenAt: ReadonlyMap<string, number>;
  } = $props();

  let readAt = $state(0);

  let items: readonly AlbumSummary[] = $state([]);
  let nextCursor: string | null = $state(null);
  let names: ReadonlyMap<string, string> = $state(new Map());
  let status: "loading" | "ready" | "error" = $state("loading");
  let problem: ProblemError | null = $state(null);
  let more: "idle" | "loading" | "error" = $state("idle");
  let moreProblem: ProblemError | null = $state(null);

  async function load(): Promise<void> {
    status = "loading";
    problem = null;
    try {
      const sentAt = stamp();
      const [page, found] = await Promise.all([
        listAlbums(api, null, signal, "shared"),
        memberNames(api, signal),
      ]);
      items = page.items;
      nextCursor = page.nextCursor;
      names = found;
      readAt = sentAt;
      status = "ready";
    } catch (error) {
      if (signal.aborted) return;
      problem = readProblem(error, "The albums could not be loaded");
      status = "error";
    }
  }

  async function showMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    more = "loading";
    moreProblem = null;
    try {
      const page = await listAlbums(api, nextCursor, signal, "shared");
      // A page can repeat an album that moved across the cursor; it is listed once.
      const shown = new Set(items.map((item) => item.id));
      items = [...items, ...page.items.filter((item) => !shown.has(item.id))];
      nextCursor = page.nextCursor;
      more = "idle";
    } catch (error) {
      if (signal.aborted) return;
      moreProblem = readProblem(error, "The albums could not be loaded");
      more = "error";
    }
  }

  onMount(() => {
    void load();
  });
</script>

<div class="shared" aria-busy={status === "loading" || undefined}>
  {#if status === "loading"}
    <div class="state"><Spinner label="Loading albums" /></div>
  {:else if status === "error" && problem}
    <div class="state"><ProblemView {problem} onretry={load} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState
        icon="photos"
        title="Nothing shared with you yet"
        description="Albums people in your household share with you will appear here."
      />
    </div>
  {:else}
    <AlbumGrid {api} {items} {onopen} caption={(album: AlbumSummary) => sharedCaption(album, names)}
      marker={(album: AlbumSummary) => ((seenAt.get(album.id) ?? 0) > readAt ? null : newLabel(album))}
    />
    {#if more === "error" && moreProblem}
      <p class="more-problem">{moreProblem.title}</p>
    {/if}
    {#if nextCursor !== null}
      <div class="more">
        <Button loading={more === "loading"} onclick={showMore}>Show more albums</Button>
      </div>
    {/if}
  {/if}
</div>

<style>
  .shared {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
  }
  .state {
    display: grid;
    place-items: center;
    flex: 1;
  }
  .more-problem {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .more {
    display: flex;
    justify-content: center;
  }
</style>
