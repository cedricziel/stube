<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { call, copyText, explain, listAll } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { AdminAccount, CreatedRecoveryLink } from "./api.ts";

  let { ctx, onmade }: { ctx: ModuleContext; onmade?: () => void } = $props();

  // Reading the list needs an admin sign-in, so it waits until it is asked for.
  let managing = $state(false);
  let people: AdminAccount[] = $state([]);
  let failure: string | null = $state(null);

  /** The person the dialog is about. */
  let person = $state<AdminAccount | null>(null);
  /** The link, kept only while the dialog shows it. */
  let created = $state<CreatedRecoveryLink | null>(null);
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let shown: HTMLElement | undefined = $state();

  // The button that had the focus is gone once the link shows.
  $effect(() => {
    if (created) shown?.querySelector("input")?.focus();
  });

  const pathOf = (account: AdminAccount) =>
    `/admin/accounts/${encodeURIComponent(account.id)}/recovery-link`;
  const when = (iso: string) => dateTime(ctx.session, iso);

  async function load(): Promise<void> {
    const accounts = await listAll<AdminAccount>(
      ctx.api,
      "/admin/accounts",
      ctx.signal,
    );
    people = accounts.filter((a) => a.status === "active");
  }

  function waiting(account: AdminAccount, until: string | null): void {
    people = people.map((p) =>
      p.id === account.id ? { ...p, recovery_link_expires_at: until } : p,
    );
  }

  function close(): void {
    person = null;
    created = null;
  }

  async function make(account: AdminAccount): Promise<void> {
    if (busy) return;
    busy = true;
    refusal = null;
    try {
      const { data } = await call<CreatedRecoveryLink>(
        ctx.api,
        "POST",
        pathOf(account),
        { signal: ctx.signal },
      );
      waiting(account, data.expires_at);
      onmade?.();
      // The person may have closed the dialog meanwhile; the list offers to revoke it.
      if (person?.id === account.id) created = data;
    } catch (error) {
      if (person?.id === account.id) refusal = explain(error);
    } finally {
      busy = false;
    }
  }

  async function revoke(account: AdminAccount): Promise<void> {
    if (busy) return;
    busy = true;
    failure = null;
    try {
      await call(ctx.api, "DELETE", pathOf(account), { signal: ctx.signal });
      waiting(account, null);
      ctx.toast(`${account.display_name}'s recovery link no longer works.`);
    } catch (error) {
      failure = `${account.display_name}: ${explain(error)}`;
      // It may have been used already.
      await load().catch(() => undefined);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="type-heading">Let someone back in</h3>
<p class="type-meta muted">
  When someone cannot sign in any more, make a recovery link and hand it to them
  privately.
</p>
{#if !managing}
  <div>
    <Button onclick={() => (managing = true)}>Choose a person</Button>
  </div>
{:else}
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label="People">
      {#each people as account (account.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{account.display_name}</span>
            <span class="type-meta muted">
              {account.username}{account.recovery_link_expires_at
                ? ` · A link works until ${when(account.recovery_link_expires_at)}`
                : ""}
            </span>
          </div>
          {#if account.recovery_link_expires_at && !account.instance_admin}
            <Button
              aria-label="Revoke the link for {account.display_name}"
              disabled={busy}
              onclick={() => void revoke(account)}
            >
              Revoke link
            </Button>
          {/if}
          {#if account.instance_admin}
            <span class="type-meta muted">
              Runs this server. Make their link on the server itself.
            </span>
          {:else}
            <Button
              aria-label="Make a recovery link for {account.display_name}"
              onclick={() => {
                refusal = null;
                person = account;
              }}
            >
              Make link
            </Button>
          {/if}
        </li>
      {/each}
    </ul>
  </Loaded>
{/if}

<Dialog
  bind:open={
    () => person !== null,
    (open) => {
      if (!open) close();
    }
  }
  title={created
    ? `Recovery link for ${person?.display_name ?? ""}`
    : `Make a recovery link for ${person?.display_name ?? ""}?`}
  description={created
    ? `Works once, until ${when(created.expires_at)}. Whoever opens it can take over the account, so give it only to ${person?.display_name ?? ""}.`
    : `Whoever opens the link can take over the account ${person?.username ?? ""}, with everything it can see in Stube.`}
>
  {#if created}
    <div bind:this={shown}>
      <TextField
        label="Recovery link"
        value={created.url}
        readonly
        autocomplete="off"
        description="Shown only now. Stube cannot show it again."
      />
    </div>
  {:else}
    <ul class="effects type-body">
      <li>The link works once, for one hour.</li>
      <li>
        Using it ends {person?.display_name ?? ""}'s sign-ins in browsers and
        Stube apps, then lets them add a new way to sign in.
      </li>
      <li>
        Their passkeys, password, recovery codes, app passwords, access tokens
        and linked sign-ins keep working. So does any app that uses an app
        password or access token.
      </li>
      {#if person?.recovery_link_expires_at}
        <li>It replaces the link that still works now.</li>
      {/if}
    </ul>
    {#if refusal}
      <p class="error" role="alert">{refusal}</p>
    {/if}
  {/if}
  {#snippet actions()}
    {#if created}
      {@const url = created.url}
      <Button onclick={close}>Done</Button>
      <Button
        variant="primary"
        onclick={() =>
          void copyText(ctx, url, {
            copied: "Link copied.",
            failed: "The link could not be copied. Select it and copy it.",
          })}
      >
        Copy link
      </Button>
    {:else}
      <Button onclick={close}>Cancel</Button>
      <Button
        variant="danger"
        loading={busy}
        onclick={() => {
          if (person) void make(person);
        }}
      >
        Make link
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .list {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1 1 14rem;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }

  .effects {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding-inline-start: var(--space-4);
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
