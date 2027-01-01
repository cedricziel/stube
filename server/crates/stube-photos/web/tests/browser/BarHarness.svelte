<script lang="ts">
  import { Button } from "@stube/ui";
  import SelectionBar from "../../src/SelectionBar.svelte";

  let { late = false }: { late?: boolean } = $props();
  const actions = ["Favourite", "Archive", "Select September 2026"].map(
    (label) => ({
      id: label,
      label,
      onselect: () => undefined,
    }),
  );
</script>

{#snippet download()}
  {#if late}<Button>Download these photos</Button>{/if}
{/snippet}

<div style="inline-size: 560px">
  <SelectionBar count={2} {actions} {download} onleave={() => undefined} />
</div>
