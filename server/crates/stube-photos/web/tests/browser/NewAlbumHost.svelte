<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import NewAlbumDialog from "../../src/NewAlbumDialog.svelte";
  import type { AlbumSummary } from "../../src/albums.ts";

  let {
    api,
    signal,
    oncreated,
    onfocus,
    onfailed,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    oncreated: (album: AlbumSummary) => void;
    onfocus: (album: AlbumSummary) => void;
    onfailed: (message: string) => void;
  } = $props();

  let open = $state(false);
</script>

<button
  type="button"
  onclick={() => {
    open = true;
  }}
>
  New album
</button>
<NewAlbumDialog bind:open {api} {signal} {oncreated} {onfocus} {onfailed} />
