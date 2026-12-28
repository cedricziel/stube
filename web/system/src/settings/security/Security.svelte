<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import Passkeys from "./Passkeys.svelte";
  import Password from "./Password.svelte";
  import RecoveryCodes from "./RecoveryCodes.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<h2 class="type-title">Security</h2>
<p class="intro type-body">What proves that it is you when you sign in.</p>
<div class="sections">
  <Passkeys {ctx} />
  <Password {ctx} />
  <RecoveryCodes {ctx} />
</div>

<style>
  .sections {
    display: grid;
  }
</style>
