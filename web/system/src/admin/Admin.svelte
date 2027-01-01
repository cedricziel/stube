<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { ProblemView, provideUiTexts, type UiTexts } from "@stube/ui";
  import { untrack } from "svelte";
  import Sectioned from "../Sectioned.svelte";
  import Backups from "./Backups.svelte";
  import { isInstanceAdmin } from "./instance.ts";
  import Modules from "./Modules.svelte";
  import MountHouseholds from "./MountHouseholds.svelte";
  import RecoveryLinks from "./RecoveryLinks.svelte";
  import { canAdmin } from "./roles.ts";
  import { adminSections } from "./sections.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx, uiTexts }: { ctx: ModuleContext; uiTexts?: UiTexts } = $props();
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });

  // Members may read the member list, so the server would not refuse the first request; the
  // server still refuses every change they could send.
  const forbidden = new ProblemError(
    { type: "urn:stube:problem:forbidden", title: t.admin.forbidden },
    new Response(null, { status: 403 }),
  );
</script>

{#if canAdmin(ctx.session.role)}
  <!-- Wait for the whole list, so no row appears above another later. -->
  {#await isInstanceAdmin(ctx) then instanceAdmin}
    <Sectioned
      {ctx}
      label={t.admin.label}
      sections={adminSections(instanceAdmin)}
      drill
      home="/overview"
    />
  {/await}
{:else}
  {#await isInstanceAdmin(ctx) then instanceAdmin}
    <!-- Who runs the server without managing this household still hears of backups and
         lets people back in. -->
    {#if instanceAdmin}
      <div class="instance">
        <Backups {ctx} />
        <MountHouseholds {ctx} />
        <section>
          <Modules {ctx} />
        </section>
        <section>
          <RecoveryLinks {ctx} />
        </section>
      </div>
    {:else}
      <div class="forbidden">
        <ProblemView problem={forbidden} />
      </div>
    {/if}
  {/await}
{/if}

<style>
  .instance {
    display: grid;
    gap: var(--space-8);
    align-content: start;
    overflow: auto;
    block-size: 100%;
    padding: var(--space-6);
    background: var(--surface);
  }

  section {
    display: grid;
    gap: var(--space-2);
  }

  .forbidden {
    display: grid;
    place-items: center;
    block-size: 100%;
    padding: var(--space-6);
    background: var(--surface);
  }
</style>
