<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    ProgressBar,
    StatGrid,
    Table,
    TextField,
    type TableColumn,
    type TableSort,
  } from "@stube/ui";
  import { apiClient, explain } from "../api.ts";
  import { bytes, GB } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import { householdStats, type StorageLevel } from "../storage.ts";
  import { isInstanceAdmin } from "./instance.ts";
  import MountHouseholds from "./MountHouseholds.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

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
  /** The household's physical usage; null without household-management permission. */
  let household: StorageLevel | null = $state(null);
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
  const collator = $derived(new Intl.Collator(ctx.session.locale));

  const columns: TableColumn<Account>[] = [
    {
      id: "name",
      header: t.storage.account,
      render: (account) => account.name,
      priority: 1,
    },
    {
      id: "used",
      header: t.storage.used,
      align: "end",
      render: (account) =>
        account.used_bytes === null ? "—" : size(account.used_bytes),
    },
    {
      id: "reserved",
      header: t.storage.reserved,
      align: "end",
      render: (account) => size(account.reserved_bytes),
    },
    {
      id: "limit",
      header: t.storage.quota,
      align: "end",
      render: (account) =>
        account.limit_bytes === null
          ? t.storage.noLimit
          : size(account.limit_bytes),
    },
  ];

  /** The default sort is explicit: account name, ascending. */
  let sort: TableSort = $state({ column: "name", direction: "ascending" });

  const sorted = $derived.by(() => {
    const column = sort?.column ?? "name";
    const direction = sort?.direction === "descending" ? -1 : 1;
    return [...accounts].sort((left, right) => {
      let result: number;
      switch (column) {
        case "used":
          result = (left.used_bytes ?? 0) - (right.used_bytes ?? 0);
          break;
        case "reserved":
          result = left.reserved_bytes - right.reserved_bytes;
          break;
        case "limit": {
          const leftLimit = left.limit_bytes ?? Number.POSITIVE_INFINITY;
          const rightLimit = right.limit_bytes ?? Number.POSITIVE_INFINITY;
          result =
            leftLimit === rightLimit ? 0 : leftLimit < rightLimit ? -1 : 1;
          break;
        }
        default:
          result = collator.compare(left.name, right.name);
      }
      // Name keeps the order deterministic when two values are equal.
      if (result === 0) result = collator.compare(left.name, right.name);
      return result * direction;
    });
  });

  const totalUsed = $derived(
    accounts.reduce((sum, account) => sum + (account.used_bytes ?? 0), 0),
  );
  const totalReserved = $derived(
    accounts.reduce((sum, account) => sum + account.reserved_bytes, 0),
  );
  const summary = $derived({
    scope: t.storage.total(accounts.length),
    cells: {
      name: "",
      used: size(totalUsed),
      reserved: size(totalReserved),
      limit: "",
    },
  });
  const stats = $derived(
    household ? householdStats(ctx.session, household) : [],
  );

  async function load(): Promise<void> {
    const [quotas, members, usage] = await Promise.all([
      apiClient(ctx.api)
        .GET("/api/v1/storage/quotas", { signal: ctx.signal })
        .then(({ data }) => data.items),
      apiClient(ctx.api)
        .GET("/api/v1/household/members", { signal: ctx.signal })
        .then(({ data }) => data.items),
      apiClient(ctx.api).GET("/api/v1/storage/usage", { signal: ctx.signal }),
    ]);
    household = usage.data.household ?? null;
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
      const { signal } = ctx;
      const path = { account_id: account.account_id };
      await (limit === null
        ? apiClient(ctx.api).DELETE(
            "/api/v1/storage/quotas/accounts/{account_id}",
            { params: { path }, signal },
          )
        : apiClient(ctx.api).PUT(
            "/api/v1/storage/quotas/accounts/{account_id}",
            {
              params: { path },
              body: { limit_bytes: limit },
              signal,
            },
          ));
      account.limit_bytes = limit;
      ctx.toast(
        limit === null
          ? t.storage.limitRemoved(account.name)
          : t.storage.changed(account.name, size(limit)),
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
      invalid = t.storage.invalid(number.format(2.5));
      return;
    }
    invalid = undefined;
    void save(limit);
  }
</script>

<h2 class="type-title">{t.admin.sections.storage}</h2>
<p class="intro">{t.admin.intros.storage}</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <div class="content">
    {#if stats.length}
      <div class="card">
        <StatGrid columns={3} {stats} />
      </div>
    {/if}
    {#snippet cellContent(column: TableColumn<Account>, account: Account)}
      {#if column.id === "used"}
        <div class="used">
          <span>
            {account.used_bytes === null ? "—" : size(account.used_bytes)}
          </span>
          {#if account.limit_bytes !== null && account.used_bytes !== null}
            <ProgressBar
              label={t.storage.storageOf(account.name)}
              value={account.used_bytes / account.limit_bytes}
            />
          {/if}
        </div>
      {:else}
        {column.render(account)}
      {/if}
    {/snippet}
    {#snippet quotaAction(account: Account)}
      <Button
        aria-label={t.storage.changeOf(account.name)}
        onclick={() => {
          edit(account);
        }}
      >
        {t.storage.change}
      </Button>
    {/snippet}
    <div class="card">
      <Table
        label={t.storage.quotas}
        {columns}
        rows={sorted}
        {sort}
        onSortChange={(value: TableSort) => (sort = value)}
        {summary}
        rowKey={(account: Account) => account.account_id}
        cell={cellContent}
        actions={quotaAction}
        actionHeader={t.storage.manage}
      />
    </div>
  </div>
</Loaded>
{#await isInstanceAdmin(ctx) then admin}
  {#if admin}
    <div class="folders">
      <MountHouseholds {ctx} />
    </div>
  {/if}
{/await}

<Dialog
  bind:open={
    () => editing !== null,
    (open) => {
      if (!open) editing = null;
    }
  }
  title={t.storage.quotaOf(editing?.name ?? "")}
  description={t.storage.quotaAdvice}
>
  <form id="quota" onsubmit={submit}>
    <TextField
      label={t.storage.inGigabytes}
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
      {t.common.cancel}
    </Button>
    {#if editing && editing.limit_bytes !== null}
      <Button disabled={busy} onclick={() => void save(null)}>
        {t.storage.removeLimit}
      </Button>
    {/if}
    <Button type="submit" form="quota" variant="primary" loading={busy}>
      {t.common.save}
    </Button>
  {/snippet}
</Dialog>

<style>
  .content {
    display: grid;
    gap: var(--space-4);
  }

  .folders {
    margin-block: var(--space-4) 0;
  }

  .used {
    display: grid;
    gap: var(--space-1);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
