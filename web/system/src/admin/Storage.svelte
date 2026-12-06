<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar, TextField } from "@stube/ui";
  import { call, explain, listAll } from "../api.ts";
  import { bytes } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { AccountQuota, Member } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const GB = 1e9;

  interface Account extends AccountQuota {
    readonly name: string;
  }

  let accounts: Account[] = $state([]);
  /** The account whose quota is being changed. */
  let editing: Account | null = $state(null);
  let gigabytes = $state("");
  let invalid: string | undefined = $state();
  let failure: string | null = $state(null);
  let busy = $state(false);

  const size = (count: number) => bytes(ctx.session, count);

  async function load(): Promise<void> {
    const [quotas, members] = await Promise.all([
      listAll<AccountQuota>(ctx.api, "/storage/quotas", ctx.signal),
      listAll<Member>(ctx.api, "/household/members", ctx.signal),
    ]);
    const names = new Map(members.map((m) => [m.id, m.display_name]));
    accounts = quotas.map((q) => ({
      ...q,
      name: names.get(q.account_id) ?? q.account_id,
    }));
  }

  function edit(account: Account): void {
    editing = account;
    gigabytes =
      account.limit_bytes === null ? "" : String(account.limit_bytes / GB);
    invalid = undefined;
    failure = null;
  }

  /** Sends the change; `limit` null removes the quota. */
  async function save(limit: number | null): Promise<void> {
    const account = editing;
    if (!account || busy) return;
    busy = true;
    failure = null;
    try {
      await call(
        ctx.api,
        limit === null ? "DELETE" : "PUT",
        `/storage/quotas/accounts/${encodeURIComponent(account.account_id)}`,
        limit === null
          ? { signal: ctx.signal }
          : { body: { limit_bytes: limit }, signal: ctx.signal },
      );
      account.limit_bytes = limit;
      ctx.toast(
        limit === null
          ? `${account.name} has no storage limit now.`
          : `${account.name}'s quota is now ${size(limit)}.`,
      );
      if (editing === account) editing = null;
    } catch (error) {
      if (editing === account) failure = explain(error);
    } finally {
      busy = false;
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const value = Number(gigabytes.trim().replace(",", "."));
    if (!gigabytes.trim() || !Number.isFinite(value) || value <= 0) {
      invalid = "Enter a number of gigabytes above 0.";
      return;
    }
    invalid = undefined;
    void save(Math.round(value * GB));
  }
</script>

<h2 class="type-title">Storage</h2>
<Loaded {load}>
  <ul class="list">
    {#each accounts as account (account.account_id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{account.name}</span>
          <span class="type-meta">
            {account.limit_bytes === null
              ? `${size(account.used_bytes)} · No limit`
              : `${size(account.used_bytes)} of ${size(account.limit_bytes)}`}
          </span>
          {#if account.limit_bytes !== null}
            <ProgressBar
              label="Storage of {account.name}"
              value={account.used_bytes / account.limit_bytes}
            />
          {/if}
          {#if account.reserved_bytes > 0}
            <span class="type-meta muted">
              {size(account.reserved_bytes)} reserved for uploads
            </span>
          {/if}
        </div>
        <Button
          aria-label="Change quota of {account.name}"
          onclick={() => {
            edit(account);
          }}
        >
          Change quota
        </Button>
      </li>
    {/each}
  </ul>
</Loaded>

<Dialog
  bind:open={
    () => editing !== null,
    (open) => {
      if (!open) editing = null;
    }
  }
  title="Quota of {editing?.name ?? ''}"
  description="A quota below the current use only stops new uploads."
>
  <form id="quota" onsubmit={submit}>
    <TextField
      label="Quota in GB"
      inputmode="decimal"
      bind:value={gigabytes}
      error={invalid}
    />
  </form>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        editing = null;
      }}
    >
      Cancel
    </Button>
    {#if editing?.limit_bytes !== null}
      <Button disabled={busy} onclick={() => void save(null)}>
        Remove limit
      </Button>
    {/if}
    <Button type="submit" form="quota" variant="primary" loading={busy}>
      Save
    </Button>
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
    gap: var(--space-4);
    align-items: center;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    flex: 1;
    gap: var(--space-1);
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
