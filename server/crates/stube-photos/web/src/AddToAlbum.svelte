<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import Lazy from "./Lazy.svelte";
  import {
    addBlock,
    addOutcome,
    addSummary,
    addToAlbum,
    canonicalAssetIds,
    createAddKeyHolder,
    retriesWithSameKey,
    type AlbumSummary,
    type PickerOutcome,
  } from "./albums.ts";
  import { photosTexts } from "./texts/index.ts";

  let {
    open = $bindable(false),
    api,
    signal,
    ids,
    ondone,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** The photos to add, as they were when the picker was opened. */
    ids: readonly string[];
    /**
     * The add worked, the picker is closed and focus is back where it was. `failed` are the photos
     * the album did not take and does not hold either.
     */
    ondone: (message: string, failed: readonly string[]) => void;
  } = $props();

  const texts = photosTexts();
  const keys = createAddKeyHolder();
  let failed: readonly string[] = [];

  // Every opening is a request of its own: a key never outlives the picker it was made for.
  $effect(() => {
    if (open) keys.reset();
  });

  async function add(album: AlbumSummary): Promise<PickerOutcome> {
    // More than one add takes is refused here, before any request, whatever the caller allowed.
    const block = addBlock(canonicalAssetIds(ids).length, texts);
    if (block !== null) return { ok: false, message: block };
    // This add's own key: a later add may hold another by the time this one answers.
    const key = keys.keyFor(album.id, ids);
    try {
      const result = await addToAlbum(api, album.id, ids, key, signal);
      keys.release(key);
      failed = result.skipped
        .filter((skipped) => skipped.reason !== "already-present")
        .map((skipped) => skipped.id);
      return { ok: true, message: addSummary(result, texts) };
    } catch (error) {
      // Only an answer that may be lost keeps the key; any other one was stored under it.
      if (!retriesWithSameKey(error)) keys.release(key);
      return addOutcome(error, texts);
    }
  }
</script>

<Lazy
  load={() => import("./AlbumPicker.svelte")}
  wanted={open}
  onfailed={() => {
    open = false;
  }}
>
  {#snippet children({ default: AlbumPicker })}
    <AlbumPicker
      bind:open
      {api}
      {signal}
      onsubmit={add}
      ondone={(message: string) => {
        ondone(message, failed);
      }}
    />
  {/snippet}
</Lazy>
