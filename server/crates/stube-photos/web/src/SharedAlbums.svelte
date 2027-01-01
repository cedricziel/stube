<script lang="ts">
  import { onMount } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import type { ProblemError } from "@stube/sdk";
  import { EmptyState, ProblemView, Spinner } from "@stube/ui";
  import type { AlbumSummary } from "./albums.ts";
  import { sharedCaption } from "./album-text.ts";
  import { albumsTexts } from "./texts/albums-en.ts";
  import type { AskAlbum } from "./album-actions.ts";
  import AlbumGrid from "./AlbumGrid.svelte";
  import { memberNames } from "./members.ts";

  /**
   * The albums other people of the household share with the member. The section reads them, so that
   * the switch's number and these tiles come from the same read.
   */
  let {
    api,
    signal,
    items,
    problem,
    onretry,
    onopen,
    marker,
    onmenu,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** Null until they were read once. */
    items: readonly AlbumSummary[] | null;
    /** Why they could not be read, while there is nothing to show. */
    problem: ProblemError | null;
    onretry: () => void;
    onopen: (id: string) => void;
    /** What a tile says is new, or null. */
    marker: (album: AlbumSummary) => string | null;
    onmenu?: AskAlbum | undefined;
  } = $props();

  const texts = albumsTexts();
  let names: ReadonlyMap<string, string> | null = $state(null);
  onMount(() => {
    void memberNames(api, signal).then((found) => {
      names = found;
    });
  });
  const loading = $derived(
    problem === null && (items === null || names === null),
  );
</script>

<div class="shared" aria-busy={loading || undefined}>
  {#if problem}
    <div class="state"><ProblemView {problem} {onretry} /></div>
  {:else if items === null || names === null}
    <div class="state"><Spinner label={texts.loading} /></div>
  {:else if items.length === 0}
    <div class="state">
      <EmptyState
        icon="photos"
        title={texts.nothingShared}
        description={texts.nothingSharedMeaning}
      />
    </div>
  {:else}
    {const known = $derived(names)}
    <AlbumGrid
      {api}
      {items}
      {onopen}
      {marker}
      {onmenu}
      caption={(album: AlbumSummary) => sharedCaption(album, known, texts)}
    />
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
</style>
