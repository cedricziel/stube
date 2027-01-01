<script lang="ts">
  import type { ComponentProps } from "svelte";
  import Lazy from "./Lazy.svelte";
  import type NewAlbumDialog from "./NewAlbumDialog.svelte";

  /** The dialog that creates an album, fetched when it is first opened. */
  let {
    open = $bindable(false),
    ...rest
  }: ComponentProps<typeof NewAlbumDialog> = $props();
</script>

<Lazy wanted={open} load={() => import("./NewAlbumDialog.svelte")}>
  {#snippet children({ default: Dialog })}
    <Dialog bind:open {...rest} />
  {/snippet}
</Lazy>
