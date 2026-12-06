<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import AppPasswords from "./AppPasswords.svelte";
  import Tokens from "./Tokens.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<h2 class="type-title">App passwords and tokens</h2>
<div class="parts">
  <AppPasswords {ctx} />
  <Tokens {ctx} />
</div>

<style>
  .parts {
    display: grid;
    gap: var(--space-8);
  }
</style>
