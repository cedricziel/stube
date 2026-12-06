<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import JoinRules from "./JoinRules.svelte";
  import Recoveries from "./Recoveries.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<h2 class="type-title">Sign-in</h2>
<section class="part">
  <JoinRules {ctx} />
</section>
<section class="part">
  <Recoveries {ctx} />
</section>

<style>
  .part {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-8);
  }
</style>
