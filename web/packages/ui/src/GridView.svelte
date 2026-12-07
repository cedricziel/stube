<script lang="ts" generics="T">
  import Collection from "./Collection.svelte";
  import type { CollectionProps } from "./types.ts";

  let {
    selected = $bindable([]),
    scrollTop = $bindable(0),
    ...rest
  }: CollectionProps<T> & {
    /** Minimum cell width in px; the grid fits as many columns as the width allows. */
    cellWidth: number;
    /** Row height in px; every row has this height, which virtualisation relies on. */
    rowHeight: number;
  } = $props();
</script>

<Collection {...rest} bind:selected bind:scrollTop />
