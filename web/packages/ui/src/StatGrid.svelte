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

<div class="grid" style:--columns={columns}>
  {#each stats as stat (stat.label)}<Stat {...stat} {variant} />{/each}
</div>

<style>
  /* As many columns as asked for, and fewer where the words grow too wide for them. The half
     pixel keeps a rounded width from losing a column. */
  .grid {
    --count: var(--columns);
    display: grid;
    gap: var(--space-3);
    grid-template-columns: repeat(
      auto-fill,
      minmax(
        max(
          min(calc(120px * max(1, var(--text-scale, 1))), 100%),
          calc(
            (100% - var(--space-3) * (var(--count) - 1)) / var(--count) - 0.5px
          )
        ),
        1fr
      )
    );
  }
  @media (max-width: 720px) {
    .grid {
      --count: 2;
    }
  }
</style>
