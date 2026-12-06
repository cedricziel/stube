<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar, TextField } from "@stube/ui";
  import { call, explain, listAll } from "../api.ts";
  import { bytes, GB } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { AccountQuota, Member } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** A member's row; usage is null when the quota list has no entry for them. */
  interface Account {
    readonly account_id: string;
    readonly name: string;
    limit_bytes: number | null;
    readonly used_bytes: number | null;
    readonly reserved_bytes: number;
  }

  let accounts: Account[] = $state([]);
  /** The account whose quota is being changed. */
  let editing: Account | null = $state(null);
  let gigabytes = $state("");
  let invalid: string | undefined = $state();
  /** A refusal shown in the dialog. */
  let refusal: string | null = $state(null);
  /** A refusal that came after the dialog was closed. */
  let failure: string | null = $state(null);
  let busy = $state(false);

  const size = (count: number) => bytes(ctx.session, count);
  const number = $derived(
    new Intl.NumberFormat(ctx.session.locale, {
      maximumFractionDigits: 3,
      useGrouping: false,
    }),
  );
  const decimal = $derived(
    number.formatToParts(1.5).find((p) => p.type === "decimal")?.value ?? ".",
  );
  /** Digits with at most one decimal separator of the person's locale, no grouping. */
  const pattern = $derived(new RegExp(`^\\d+(?:[${decimal}]\\d+)?$`));

  async function load(): Promise<void> {
    const [quotas, members] = await Promise.all([
      listAll<AccountQuota>(ctx.api, "/storage/quotas", ctx.signal),
      listAll<Member>(ctx.api, "/household/members", ctx.signal),
    ]);
    // Rows come from the members, so someone without a quota entry can still get one.
    const byAccount = new Map(quotas.map((q) => [q.account_id, q]));
    accounts = members.map((m) => {
      const quota = byAccount.get(m.id);
      return {
        account_id: m.id,
        name: m.display_name,
        limit_bytes: quota?.limit_bytes ?? null,
        used_bytes: quota?.used_bytes ?? null,
        reserved_bytes: quota?.reserved_bytes ?? 0,
      };
    });
  }

  function usage(account: Account): string {
    const { used_bytes: used, limit_bytes: limit } = account;
    if (limit === null)
      return used === null ? "No limit" : `${size(used)} · No limit`;
    return used === null
      ? `Limit ${size(limit)}`
      : `${size(used)} of ${size(limit)}`;
  }

  function edit(account: Account): void {
    editing = account;
    gigabytes =
      account.limit_bytes === null
        ? ""
        : number.format(account.limit_bytes / GB);
    invalid = undefined;
    refusal = null;
  }

  /** Sends the change; `limit` null removes the quota. */
  async function save(limit: number | null): Promise<void> {
    const account = editing;
    if (!account || busy) return;
    busy = true;
    refusal = null;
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
      // The dialog may have been closed while the request was on its way.
      if (editing === account) refusal = explain(error);
      else failure = explain(error);
    } finally {
      busy = false;
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const text = gigabytes.trim();
    const limit = pattern.test(text)
      ? Math.round(Number(text.replace(decimal, ".")) * GB)
      : NaN;
    if (!Number.isSafeInteger(limit) || limit < 1) {
      invalid = `Enter a number of gigabytes, such as 50 or ${number.format(2.5)}.`;
      return;
    }
    invalid = undefined;
    void save(limit);
  }
</script>

<h2 class="type-title">Storage</h2>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list">
    {#each accounts as account (account.account_id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{account.name}</span>
          <span class="type-meta">{usage(account)}</span>
          {#if account.limit_bytes !== null && account.used_bytes !== null}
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
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        editing = null;
      }}
    >
      Cancel
    </Button>
    {#if editing && editing.limit_bytes !== null}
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
