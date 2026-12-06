<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { ProblemView } from "@stube/ui";
  import Sectioned from "../Sectioned.svelte";
  import { grantable } from "./roles.ts";
  import { SECTIONS } from "./sections.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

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

{#if grantable(ctx.session.role).length > 0}
  <Sectioned {ctx} label="Admin" sections={SECTIONS} />
{:else}
  <div class="forbidden">
    <ProblemView problem={forbidden} />
  </div>
{/if}

<style>
  .forbidden {
    display: grid;
    place-items: center;
    block-size: 100%;
    padding: var(--space-6);
    background: var(--surface);
  }
</style>
