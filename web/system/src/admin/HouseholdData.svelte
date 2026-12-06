<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import { asProblem, call, explain, RetryKey, sectionSignal } from "../api.ts";
  import Export from "../Export.svelte";
  import Loaded from "../Loaded.svelte";
  import type { Household } from "./api.ts";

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
    const { data } = await call<Household>(ctx.api, "GET", "/household", {
      signal,
    });
    name = data.name;
  }

  async function deleteHousehold(): Promise<void> {
    if (busy || typed !== name) return;
    busy = true;
    refusal = null;
    try {
      await call(ctx.api, "DELETE", "/household", {
        idempotencyKey: deletion.for(null),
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

<h2 class="type-title">Household data</h2>
{#if deleted}
  <div class="part">
    <p class="type-body" role="status">The household {name} was deleted.</p>
    <p class="type-body">
      Members lose access now. <a href="/">Go to sign-in</a>
    </p>
  </div>
{:else}
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <section class="part">
      <h3 class="type-heading">Export</h3>
      <p class="type-meta muted">
        A ZIP archive of everything the household stored, readable without
        Stube. The download stays available for 7 days.
      </p>
      <Export {ctx} scope="household" label="Export household" />
    </section>
    <section class="part">
      <h3 class="type-heading">Delete household</h3>
      <p class="type-meta muted">
        Deletes the household and everything in it for every member. Export it
        first if you want to keep anything.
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
          Delete household
        </Button>
      </div>
    </section>
  </Loaded>
{/if}

<Dialog
  bind:open={deleting}
  title="Delete {name}?"
  description="Every member loses access at once, and all of the household's data is deleted for good."
>
  <TextField label="Type {name} to confirm" bind:value={typed} />
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        deleting = false;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      loading={busy}
      disabled={typed !== name}
      onclick={() => void deleteHousehold()}
    >
      Delete household
    </Button>
  {/snippet}
</Dialog>

<style>
  .part {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-8);
  }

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
