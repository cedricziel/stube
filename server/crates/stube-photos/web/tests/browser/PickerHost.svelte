<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import AlbumPicker from "../../src/AlbumPicker.svelte";
  import type { AlbumSummary, PickerOutcome } from "../../src/albums.ts";

  let {
    api,
    signal,
    onsubmit,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    onsubmit: (album: AlbumSummary) => Promise<PickerOutcome>;
  } = $props();

  let open = $state(false);
</script>

<button
  type="button"
  onclick={() => {
    open = true;
  }}
>
  Add to album
</button>
<AlbumPicker bind:open {api} {signal} {onsubmit} />
