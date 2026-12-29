<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, TextField } from "@stube/ui";
  import { untrack } from "svelte";
  import { asProblem, call, explain, listAll, RetryKey } from "../api.ts";
  import type { Household } from "../admin/api.ts";
  import { ROLE_LABELS, type Role } from "../admin/roles.ts";
  import Members from "../admin/Members.svelte";
  import Loaded from "../Loaded.svelte";
  import type { Me, MyHousehold } from "./api.ts";
  import type { SettingsContext } from "./appearance.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let { ctx }: { ctx: ModuleContext } = $props();

  const account = untrack(() => (ctx as SettingsContext).account);

  let households: MyHousehold[] = $state([]);
  /** Instance admins may always create households; others only when the instance allows it. */
  let mayCreate = $state(false);
  let failure: string | null = $state(null);
  let switching: string | null = $state(null);

  let reviewing = $state(false);
  let leaving = $state(false);
  let busy = $state(false);
  let refusal: string | null = $state(null);

  let name = $state("");
  let creating = $state(false);
  let createFailure: string | null = $state(null);
  const retry = new RetryKey();

  const current = $derived(households.find((h) => h.current) ?? null);
  const roleLabel = (role: string) =>
    role in ROLE_LABELS ? ROLE_LABELS[role as Role] : role;

  async function load(): Promise<void> {
    const [items, me] = await Promise.all([
      listAll<MyHousehold>(ctx.api, "/me/households", ctx.signal),
      call<Me>(ctx.api, "GET", "/me", { signal: ctx.signal }),
    ]);
    households = items;
    mayCreate = me.data.instance_admin;
  }

  async function switchTo(household: MyHousehold): Promise<void> {
    if (!account) return;
    switching = household.id;
    failure = null;
    try {
      await account.switchTo(household.id);
    } catch (error) {
      failure = explain(error);
    } finally {
      switching = null;
    }
  }

  async function leave(): Promise<void> {
    if (busy || !ctx.session.accountId) return;
    busy = true;
    refusal = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/household/members/${encodeURIComponent(ctx.session.accountId)}`,
        { signal: ctx.signal },
      );
    } catch (error) {
      refusal = explain(error);
      return;
    } finally {
      busy = false;
    }
    leaving = false;
    // The session still points at the household just left, so it moves on.
    const left = current?.name;
    const next = households.find((h) => !h.current);
    households = households.filter((h) => !h.current);
    if (next) await switchTo(next);
    else await account?.signOut();
    // Still here: a window kept the page open, or the switch failed.
    failure ??= next
      ? t.households.leftSwitch(left)
      : t.households.leftSignOut(left);
  }

  async function create(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (creating) return;
    creating = true;
    createFailure = null;
    const body = { name: name.trim() };
    try {
      const { data } = await call<Household>(ctx.api, "POST", "/households", {
        body,
        idempotencyKey: retry.for(body),
        signal: ctx.signal,
      });
      retry.settle();
      households = [
        ...households,
        { id: data.id, name: data.name, role: "owner", current: false },
      ];
      name = "";
      ctx.toast(t.households.created(data.name));
    } catch (error) {
      const problem = asProblem(error);
      retry.settle(problem);
      createFailure = explain(problem);
    } finally {
      creating = false;
    }
  }
</script>

<h2 class="type-title">{t.settings.sections.households}</h2>
<p class="intro type-body">{t.households.intro}</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <div class="card">
    <ul class="list" aria-label={t.households.list}>
      {#each households as household (household.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{household.name}</span>
            <span class="type-meta muted">{roleLabel(household.role)}</span>
          </div>
          {#if household.current}
            <span class="badge type-label">{t.households.current}</span>
          {:else if account}
            <Button
              aria-label={t.households.switchTo(household.name)}
              loading={switching === household.id}
              disabled={switching !== null}
              onclick={() => void switchTo(household)}
            >
              {t.households.switch}
            </Button>
          {/if}
        </li>
      {/each}
    </ul>

    {#if current}
      <Button
        disabled={switching !== null}
        onclick={() => {
          reviewing = true;
        }}
      >
        {t.households.members(current.name)}
      </Button>
      <Dialog
        bind:open={reviewing}
        title={t.households.members(current.name)}
        description={t.households.membersAdvice}
      >
        <Members {ctx} readOnly />
        {#snippet actions()}
          <Button
            onclick={() => {
              reviewing = false;
            }}
          >
            {t.common.close}
          </Button>
        {/snippet}
      </Dialog>
    {/if}
  </div>

  {#if mayCreate}
    <form class="form card" onsubmit={create}>
      <h3 class="type-heading">{t.households.new}</h3>
      <TextField label={t.households.name} bind:value={name} required />
      {#if createFailure}
        <p class="error" role="alert">{createFailure}</p>
      {/if}
      <div>
        <Button
          type="submit"
          variant="primary"
          loading={creating}
          disabled={name.trim() === ""}
        >
          {t.households.create}
        </Button>
      </div>
    </form>
  {/if}

  {#if current}
    <div class="card danger">
      <p class="type-body">
        {t.households.leaveEffect(current.name)}
      </p>
      <div>
        <Button
          variant="danger"
          aria-label={t.households.leaveOne(current.name)}
          onclick={() => {
            leaving = true;
            refusal = null;
          }}
        >
          {t.households.leave}
        </Button>
      </div>
    </div>
  {/if}
</Loaded>

<Dialog
  bind:open={leaving}
  title={t.households.leaveQuestion(current?.name)}
  description={households.length > 1
    ? t.households.leaveToOther
    : t.households.leaveLast}
>
  <p>
    {t.households.leavePrivate}
  </p>
  {#if refusal}
    <p class="error" role="alert">{refusal}</p>
  {/if}
  {#snippet actions()}
    <Button
      onclick={() => {
        leaving = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void leave()}>
      {t.households.leaveAction}
    </Button>
  {/snippet}
</Dialog>

<style>
  .card :global(> button) {
    justify-self: start;
  }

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

  .badge {
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-xs);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .form {
    display: grid;
    gap: var(--space-4);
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
</style>
