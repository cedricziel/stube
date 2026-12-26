<script lang="ts" module>
  import { ProblemError } from "@stube/sdk";

  // Members may read the member list, so the server would not refuse the first request; the
  // server still refuses every change they could send.
  const forbidden = new ProblemError(
    {
      type: "urn:stube:problem:forbidden",
      title: "Only household owners and admins can use Admin",
    },
    new Response(null, { status: 403 }),
  );
</script>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { ProblemView } from "@stube/ui";
  import Sectioned from "../Sectioned.svelte";
  import Backups from "./Backups.svelte";
  import { isInstanceAdmin } from "./instance.ts";
  import { canAdmin } from "./roles.ts";
  import { SECTIONS } from "./sections.ts";

  let { ctx }: { ctx: ModuleContext } = $props();
</script>

{#if canAdmin(ctx.session.role)}
  <Sectioned {ctx} label="Admin" sections={SECTIONS} />
{:else}
  {#await isInstanceAdmin(ctx) then instanceAdmin}
    <!-- Who runs the server without managing this household still hears of backups. -->
    {#if instanceAdmin}
      <div class="backups">
        <Backups {ctx} />
      </div>
    {:else}
      <div class="forbidden">
        <ProblemView problem={forbidden} />
      </div>
    {/if}
  {/await}
{/if}

<style>
  .backups {
    block-size: 100%;
    padding: var(--space-6);
    background: var(--surface);
  }

  .forbidden {
    display: grid;
    place-items: center;
    block-size: 100%;
    padding: var(--space-6);
    background: var(--surface);
  }
</style>
