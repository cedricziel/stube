<script lang="ts">
  import Stat from "./Stat.svelte";
  import type { StatValue } from "./types.ts";
  let {
    stats,
    columns = 3,
    variant = "card",
  }: {
    stats: readonly {
      label: string;
      value: StatValue;
      unit?: string;
      delta?: number;
      hint?: string;
      loading?: boolean;
      href?: string;
    }[];
    columns?: 2 | 3 | 4;
    variant?: "card" | "inline" | "compact";
  } = $props();
</script>

<div class="grid cols-{columns}">
  {#each stats as stat (stat.label)}<Stat {...stat} {variant} />{/each}
</div>

<style>
  .grid {
    display: grid;
    gap: var(--space-3);
  }
  .cols-2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .cols-3 {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .cols-4 {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  @media (max-width: 720px) {
    .grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
