<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { apiClient, copyText, explain } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { AdminAccount, CreatedRecoveryLink } from "./api.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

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

  const when = (iso: string) => dateTime(ctx.session, iso);

  async function load(): Promise<void> {
    const accounts = (
      await apiClient(ctx.api).GET("/api/v1/admin/accounts", {
        signal: ctx.signal,
      })
    ).data.items;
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
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/admin/accounts/{id}/recovery-link",
        { params: { path: { id: account.id } }, signal: ctx.signal },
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
      await apiClient(ctx.api).DELETE(
        "/api/v1/admin/accounts/{id}/recovery-link",
        { params: { path: { id: account.id } }, signal: ctx.signal },
      );
      waiting(account, null);
      ctx.toast(t.recoveryLinks.revoked(account.display_name));
    } catch (error) {
      failure = `${account.display_name}: ${explain(error)}`;
      // It may have been used already.
      await load().catch(() => undefined);
    } finally {
      busy = false;
    }
  }
</script>

<h3 class="type-heading">{t.recoveryLinks.title}</h3>
<p class="type-meta muted">
  {t.recoveryLinks.intro}
</p>
{#if !managing}
  <div>
    <Button onclick={() => (managing = true)}>{t.recoveryLinks.choose}</Button>
  </div>
{:else}
  <Loaded {load}>
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
    <ul class="list" aria-label={t.recoveryLinks.people}>
      {#each people as account (account.id)}
        <li class="row">
          <div class="text">
            <span class="name">{account.display_name}</span>
            <span class="type-meta muted">
              {account.username}{account.recovery_link_expires_at
                ? ` · ${t.recoveryLinks.worksUntil(when(account.recovery_link_expires_at))}`
                : ""}
            </span>
          </div>
          {#if account.recovery_link_expires_at && !account.instance_admin}
            <Button
              aria-label={t.recoveryLinks.revokeOne(account.display_name)}
              disabled={busy}
              onclick={() => void revoke(account)}
            >
              {t.recoveryLinks.revoke}
            </Button>
          {/if}
          {#if account.instance_admin}
            <span class="type-meta muted">
              {t.recoveryLinks.runsServer}
            </span>
          {:else}
            <Button
              aria-label={t.recoveryLinks.makeOne(account.display_name)}
              onclick={() => {
                refusal = null;
                person = account;
              }}
            >
              {t.recoveryLinks.make}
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
    ? t.recoveryLinks.made(person?.display_name ?? "")
    : t.recoveryLinks.makeQuestion(person?.display_name ?? "")}
  description={created
    ? t.recoveryLinks.madeAdvice(
        when(created.expires_at),
        person?.display_name ?? "",
      )
    : t.recoveryLinks.makeEffect(person?.username ?? "")}
>
  {#if created}
    <div bind:this={shown}>
      <TextField
        label={t.recoveryLinks.link}
        value={created.url}
        readonly
        autocomplete="off"
        description={t.recoveryLinks.linkAdvice}
      />
    </div>
  {:else}
    <ul class="effects type-body">
      <li>{t.recoveryLinks.effects.once}</li>
      <li>
        {t.recoveryLinks.effects.ends(person?.display_name ?? "")}
      </li>
      <li>
        {t.recoveryLinks.effects.keeps}
      </li>
      {#if person?.recovery_link_expires_at}
        <li>{t.recoveryLinks.effects.replaces}</li>
      {/if}
    </ul>
    {#if refusal}
      <p class="error" role="alert">{refusal}</p>
    {/if}
  {/if}
  {#snippet actions()}
    {#if created}
      {@const url = created.url}
      <Button onclick={close}>{t.common.done}</Button>
      <Button
        variant="primary"
        onclick={() =>
          void copyText(ctx, url, {
            copied: t.recoveryLinks.copied,
            failed: t.recoveryLinks.copyFailed,
          })}
      >
        {t.recoveryLinks.copy}
      </Button>
    {:else}
      <Button onclick={close}>{t.common.cancel}</Button>
      <Button
        variant="danger"
        loading={busy}
        onclick={() => {
          if (person) void make(person);
        }}
      >
        {t.recoveryLinks.make}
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

  .name {
    font: var(--type-body-strong);
  }

  .text .type-meta {
    font: var(--type-meta);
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
