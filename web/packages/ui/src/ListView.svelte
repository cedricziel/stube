<script lang="ts" generics="T">
  import Collection from "./Collection.svelte";
  import type { CollectionProps } from "./types.ts";

  let {
    selected = $bindable([]),
    scrollTop = $bindable(0),
    rowHeight = 40,
    ...rest
  }: CollectionProps<T> & {
    /** Row height in px; every row has this height, which virtualisation relies on. */
    rowHeight?: number;
  } = $props();
</script>

<Collection {...rest} {rowHeight} bind:selected bind:scrollTop />
