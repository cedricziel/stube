<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import Passkeys from "./Passkeys.svelte";
  import Password from "./Password.svelte";
  import RecoveryCodes from "./RecoveryCodes.svelte";
  import { texts } from "../../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

<h2 class="type-title">{t.settings.sections.security}</h2>
<p class="intro type-body">{t.security.intro}</p>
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
