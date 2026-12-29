<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { asProblem, call, explain, RetryKey } from "../api.ts";
  import Export from "../Export.svelte";
  import Loaded from "../Loaded.svelte";
  import type { Me } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let username = $state("");
  let deleting = $state(false);
  let typed = $state("");
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let deleted = $state(false);
  const deletion = new RetryKey();

  async function load(): Promise<void> {
    const { data } = await call<Me>(ctx.api, "GET", "/me", {
      signal: ctx.signal,
    });
    username = data.username;
  }

  async function deleteAccount(): Promise<void> {
    if (busy || typed !== username) return;
    busy = true;
    refusal = null;
    try {
      await call(ctx.api, "DELETE", "/me", {
        idempotencyKey: deletion.for(null),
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

<h2 class="type-title">My data</h2>
<p class="intro type-body">Take a copy of your data, or delete your account.</p>
{#if deleted}
  <div class="card">
    <p class="type-body" role="status">Your account was deleted.</p>
    <p class="type-body">
      You are signed out everywhere. <a href="/">Go to sign-in</a>
    </p>
  </div>
{:else}
  <section class="card">
    <h3 class="type-heading">Export</h3>
    <p class="type-meta muted">
      A ZIP archive of your account and of what you stored in this household,
      readable without Stube. The download stays available for 7 days.
    </p>
    <Export {ctx} scope="account" label="Export my data" />
  </section>
  <section class="card danger">
    <h3 class="type-heading">Delete account</h3>
    <p class="type-meta muted">
      Deletes your account and signs you out everywhere. You leave every
      household; what you shared there stays with the household. If you are the
      only owner of a household, make someone else owner or delete the household
      first.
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
          Delete account
        </Button>
      </div>
    </Loaded>
  </section>
{/if}

<Dialog
  bind:open={deleting}
  title="Delete your account?"
  description="This cannot be undone. Export your data first if you want to keep it."
>
  <p>
    Your private calendar, calendars that only you can see, your private
    contacts and your private task list are deleted at once, in every household.
    Calendars that you share stay for the people who can see them.
  </p>
  <TextField label="Type {username} to confirm" bind:value={typed} />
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
      disabled={typed !== username}
      onclick={() => void deleteAccount()}
    >
      Delete account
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
