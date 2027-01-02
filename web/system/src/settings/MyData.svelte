<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { apiClient, asProblem, explain, RetryKey } from "../api.ts";
  import Export from "../Export.svelte";
  import Loaded from "../Loaded.svelte";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let username = $state("");
  let deleting = $state(false);
  let typed = $state("");
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let deleted = $state(false);
  const deletion = new RetryKey();

  async function load(): Promise<void> {
    const { data } = await apiClient(ctx.api).GET("/api/v1/me", {
      signal: ctx.signal,
    });
    username = data.username;
  }

  async function deleteAccount(): Promise<void> {
    if (busy || typed !== username) return;
    busy = true;
    refusal = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/me", {
        params: { header: { "Idempotency-Key": deletion.for(null) } },
        signal: ctx.signal,
      });
      deletion.settle();
      deleting = false;
      deleted = true;
    } catch (error) {
      const problem = asProblem(error);
      deletion.settle(problem);
      refusal = explain(problem);
    } finally {
      busy = false;
    }
  }
</script>

<h2 class="type-title">{t.settings.sections.data}</h2>
<p class="intro type-body">{t.data.intro}</p>
{#if deleted}
  <div class="card">
    <p class="type-body" role="status">{t.data.deleted}</p>
    <p class="type-body">
      {t.data.signedOut} <a href="/">{t.data.toSignIn}</a>
    </p>
  </div>
{:else}
  <section class="card">
    <h3 class="type-heading">{t.data.export}</h3>
    <p class="type-body muted">
      {t.data.exportAdvice}
    </p>
    <p class="type-body">
      <strong>{t.data.exportMissing}</strong>
      {t.data.exportInstead}
    </p>
    <Export {ctx} scope="account" label={t.data.exportMine} />
  </section>
  <section class="card danger">
    <h3 class="type-heading">{t.data.delete}</h3>
    <p class="type-body muted">
      {t.data.deleteEffect}
    </p>
    <!-- The user name to type comes from /me; the export does not wait for it. -->
    <Loaded {load}>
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
    </Loaded>
  </section>
{/if}

<Dialog
  bind:open={deleting}
  title={t.data.deleteQuestion}
  description={t.data.deleteFinal}
>
  <p><strong>{t.data.exportMissing}</strong></p>
  <p>
    {t.data.deletePrivate}
  </p>
  <TextField label={t.data.typeToConfirm(username)} bind:value={typed} />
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
      disabled={typed !== username}
      onclick={() => void deleteAccount()}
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
