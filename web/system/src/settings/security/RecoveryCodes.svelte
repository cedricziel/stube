<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { call, copyText, explain } from "../../api.ts";
  import { texts } from "../../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  let confirming = $state(false);
  let creating = $state(false);
  let codes: readonly string[] | null = $state(null);
  let failure: string | null = $state(null);
  let none = $state(false);

  $effect(() => {
    call<{ unused: boolean }>(ctx.api, "GET", "/me/recovery-codes", {
      signal: ctx.signal,
    }).then(
      ({ data }) => {
        none = !data.unused;
      },
      // A reminder only: without an answer the section stays as it is.
      () => {
        none = false;
      },
    );
  });

  async function create(): Promise<void> {
    if (creating) return;
    creating = true;
    failure = null;
    try {
      const { data } = await call<{ codes: string[] }>(
        ctx.api,
        "POST",
        "/me/recovery-codes",
        { signal: ctx.signal },
      );
      codes = data.codes;
      none = false;
    } catch (error) {
      failure = explain(error);
    } finally {
      creating = false;
      confirming = false;
    }
  }

  const copy = (text: string) =>
    copyText(ctx, text, {
      copied: t.recoveryCodes.copied,
      failed: t.recoveryCodes.copyFailed,
    });
</script>

<section class="card" aria-labelledby="recovery-heading">
  <h3 id="recovery-heading" class="type-heading">{t.recoveryCodes.title}</h3>
  {#if codes}
    {@const text = codes.join("\n")}
    <p class="muted">
      {t.recoveryCodes.once}
    </p>
    <ul class="codes" aria-label={t.recoveryCodes.title}>
      {#each codes as code (code)}
        <li class="type-code">{code}</li>
      {/each}
    </ul>
    <div class="actions">
      <Button variant="primary" onclick={() => void copy(text)}>
        {t.recoveryCodes.copy}
      </Button>
      <Button
        onclick={() => {
          codes = null;
        }}
      >
        {t.common.done}
      </Button>
    </div>
  {:else}
    <p class="muted">
      {t.recoveryCodes.intro}
    </p>
    {#if none}
      <p>
        {t.recoveryCodes.none}
      </p>
    {/if}
    <div>
      <Button
        onclick={() => {
          // Without a working code there is nothing to warn about.
          if (none) void create();
          else confirming = true;
        }}
        loading={creating && !confirming}
      >
        {none ? t.recoveryCodes.create : t.recoveryCodes.createNew}
      </Button>
    </div>
  {/if}
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
</section>

<Dialog
  bind:open={confirming}
  title={t.recoveryCodes.createQuestion}
  description={t.recoveryCodes.createEffect}
>
  {#snippet actions()}
    <Button
      onclick={() => {
        confirming = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="primary" loading={creating} onclick={() => void create()}>
      {t.recoveryCodes.createCodes}
    </Button>
  {/snippet}
</Dialog>

<style>
  section {
    display: grid;
    gap: var(--space-3);
  }

  h3,
  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }

  .codes {
    display: grid;
    grid-template-columns: repeat(2, max-content);
    gap: var(--space-2) var(--space-6);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .actions {
    display: flex;
    gap: var(--space-2);
  }
</style>
