<script lang="ts">
  import { GridView } from "../../src/index.ts";

  const items = Array.from({ length: 500 }, (_, i) => `Photo ${String(i + 1)}`);
  let selected: readonly string[] = $state([]);
</script>

<div style="width: 400px; height: 300px">
  <GridView
    label="Photos"
    {items}
    key={(item: string) => item}
    cellWidth={100}
    rowHeight={100}
    selection="multiple"
    bind:selected
  >
    {#snippet row(item)}<span>{item}</span>{/snippet}
  </GridView>
</div>
