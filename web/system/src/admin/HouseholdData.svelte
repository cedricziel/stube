<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    apiClient,
    asProblem,
    explain,
    RetryKey,
    sectionSignal,
  } from "../api.ts";
  import Export from "../Export.svelte";
  import Loaded from "../Loaded.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let name = $state("");
  let failure: string | null = $state(null);
  const deletion = new RetryKey();

  let deleting = $state(false);
  let typed = $state("");
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let deleted = $state(false);

  const signal = untrack(() => sectionSignal(ctx.signal));

  async function load(): Promise<void> {
    const { data } = await apiClient(ctx.api).GET("/api/v1/household", {
      signal,
    });
    name = data.name;
  }

  async function deleteHousehold(): Promise<void> {
    if (busy || typed !== name) return;
    busy = true;
    refusal = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/household", {
        params: { header: { "Idempotency-Key": deletion.for(null) } },
        signal,
      });
      deletion.settle();
      deleting = false;
      deleted = true;
    } catch (error) {
      const problem = asProblem(error);
      deletion.settle(problem);
      if (deleting) refusal = explain(problem);
      else failure = explain(problem);
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">{t.admin.sections.data}</h2>
<p class="intro">{t.admin.intros.data}</p>
{#if deleted}
  <div class="card">
    <p class="type-body" role="status">{t.data.deleted(name)}</p>
    <p class="type-body">
      {t.data.accessEnds} <a href="/">{t.data.toSignIn}</a>
    </p>
  </div>
{:else}
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <section class="card">
      <h3 class="type-heading">{t.data.export}</h3>
      <p class="type-body muted">
        {t.data.exportAdvice}
      </p>
      <p class="type-body">
        <strong>{t.data.exportMissing}</strong>
        {t.data.exportInstead}
      </p>
      <Export {ctx} scope="household" label={t.data.exportAll} />
    </section>
    <section class="card danger">
      <h3 class="type-heading">{t.data.delete}</h3>
      <p class="type-body muted">
        {t.data.deleteEffect}
      </p>
      <div>
        <Button
          variant="danger"
          onclick={() => {
            deleting = true;
            typed = "";
            refusal = null;
          }}
        >
          {t.data.delete}
        </Button>
      </div>
    </section>
  </Loaded>
{/if}

<Dialog
  bind:open={deleting}
  title={t.data.deleteQuestion(name)}
  description={t.data.deleteFinal}
>
  <p><strong>{t.data.exportMissing}</strong></p>
  <TextField label={t.data.typeToConfirm(name)} bind:value={typed} />
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        deleting = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button
      variant="danger"
      loading={busy}
      disabled={typed !== name}
      onclick={() => void deleteHousehold()}
    >
      {t.data.delete}
    </Button>
  {/snippet}
</Dialog>

<style>
  p {
    margin: 0;
  }

  a {
    border-radius: var(--radius-xs);
    color: var(--accent-ink);
    text-underline-offset: 0.2em;
  }

  a:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
