<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { isInstanceAdmin } from "./instance.ts";
  import JoinRules from "./JoinRules.svelte";
  import Providers from "./Providers.svelte";
  import Recoveries from "./Recoveries.svelte";
  import RecoveryLinks from "./RecoveryLinks.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  /** Links made here so far; the list below reads again after each. */
  let made = $state(0);
</script>

<h2 class="type-title">{t.admin.sections.signIn}</h2>
<p class="intro">{t.admin.intros.signIn}</p>
<Providers {ctx} />
<section class="card">
  <JoinRules {ctx} />
</section>
{#await isInstanceAdmin(ctx) then admin}
  {#if admin}
    <section class="card">
      <RecoveryLinks {ctx} onmade={() => (made += 1)} />
    </section>
  {/if}
{/await}
<section class="card">
  {#key made}
    <Recoveries {ctx} />
  {/key}
</section>
