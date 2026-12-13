<script lang="ts">
  import { untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import AlbumPicker from "./AlbumPicker.svelte";
  import {
    addOutcome,
    addSummary,
    addToAlbum,
    createAddKeyHolder,
    retriesWithSameKey,
    type AlbumSummary,
    type PickerOutcome,
  } from "./albums.ts";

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
    /** The add worked, the picker is closed and focus is back where it was. */
    ondone: (message: string) => void;
  } = $props();

  const keys = createAddKeyHolder();

  // Every opening is a request of its own: a key never outlives the picker it was made for.
  $effect(() => {
    void open;
    untrack(() => {
      keys.reset();
    });
  });

  async function add(album: AlbumSummary): Promise<PickerOutcome> {
    try {
      const result = await addToAlbum(api, album.id, ids, keys.keyFor(album.id, ids), signal);
      keys.reset();
      return { ok: true, message: addSummary(result) };
    } catch (error) {
      // Only an answer that may be lost keeps the key; any other one was stored under it.
      if (!retriesWithSameKey(error)) keys.reset();
      return addOutcome(error);
    }
  }
</script>

<AlbumPicker bind:open {api} {signal} onsubmit={add} {ondone} />
