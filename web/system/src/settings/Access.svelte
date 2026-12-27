<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import { discover } from "../api.ts";
  import AppPasswords from "./AppPasswords.svelte";
  import { phoneApp } from "./phone.ts";
  import Tokens from "./Tokens.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();

  /**
   * `/app-passwords?connect=<module id>` shows only what connects a phone to that app. Modules
   * open it with `ctx.openModule("system:settings", …)`.
   */
  const asked = (): string | null => ctx.route.query.get("connect");
  let app = $state(untrack(asked));
  $effect(() =>
    ctx.onRouteChange((route) => {
      app = route.query.get("connect");
    }),
  );
  const phone = $derived(
    app === null
      ? null
      : discover(ctx.api, ctx.signal).then((found) => phoneApp(found, app)),
  );
</script>

{#await phone}
  <Spinner />
{:then phone}
  {#if phone}
    {#key phone.id}
      <div class="parts">
        <AppPasswords {ctx} {phone} />
        <div>
          <Button
            variant="quiet"
            onclick={() => {
              ctx.navigate("/app-passwords");
            }}
          >
            All app passwords and tokens
          </Button>
        </div>
      </div>
    {/key}
  {:else}
    <h2 class="type-title">App passwords and tokens</h2>
    <div class="parts">
      <AppPasswords {ctx} />
      <Tokens {ctx} />
    </div>
  {/if}
{/await}

<style>
  .parts {
    display: grid;
    gap: var(--space-8);
  }
</style>
