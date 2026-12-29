<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { untrack } from "svelte";
  import { readDiscovery } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import AppPasswords from "./AppPasswords.svelte";
  import { phoneApp } from "./phone.ts";
  import Tokens from "./Tokens.svelte";
  import { texts } from "../texts/index.ts";

  const t = texts();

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
</script>

{#snippet everything()}
  <h2 class="type-title">{t.settings.sections.access}</h2>
  <p class="intro type-body">
    {t.access.intro}
  </p>
  <div class="parts">
    <AppPasswords {ctx} />
    <Tokens {ctx} />
  </div>
{/snippet}

{#if app === null}
  {@render everything()}
{:else}
  {#key app}
    <Loaded
      load={async () => phoneApp(await readDiscovery(ctx.api, ctx.signal), app)}
    >
      {#snippet children(phone)}
        {#if phone}
          <div class="parts">
            <AppPasswords {ctx} {phone} />
            <div>
              <Button
                variant="quiet"
                onclick={() => {
                  ctx.navigate("/app-passwords");
                }}
              >
                {t.access.all}
              </Button>
            </div>
          </div>
        {:else}
          {@render everything()}
        {/if}
      {/snippet}
    </Loaded>
  {/key}
{/if}

<style>
  .parts {
    display: grid;
  }
</style>
