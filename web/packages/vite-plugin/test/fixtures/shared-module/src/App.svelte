<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";

  let { ctx }: { ctx: ModuleContext } = $props();
  let count = $state(0);
</script>

<button class="counter" onclick={() => (count += 1)}>
  {ctx.module.id}: {count}
</button>

<style>
  .counter {
    padding: var(--space-2);
    color: var(--ink);
  }
</style>
