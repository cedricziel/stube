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
    const left = current?.name ?? "the household";
    const next = households.find((h) => !h.current);
    households = households.filter((h) => !h.current);
    if (next) await switchTo(next);
    else await account?.signOut();
    // Still here: a window kept the page open, or the switch failed.
    failure ??= next
      ? `You left ${left}. Switch to another household to keep using Stube.`
      : `You left ${left}. Sign out from the account menu to finish.`;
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
      ctx.toast(`${data.name} was created. You are its owner.`);
    } catch (error) {
      const problem = asProblem(error);
      retry.settle(problem);
      createFailure = explain(problem);
    } finally {
      creating = false;
    }
  }
</script>

<h2 class="type-title">Households</h2>
<p class="intro type-body">The homes you belong to.</p>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <div class="card">
    <ul class="list" aria-label="Your households">
      {#each households as household (household.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{household.name}</span>
            <span class="type-meta muted">{roleLabel(household.role)}</span>
          </div>
          {#if household.current}
            <span class="badge type-label">Current</span>
          {:else if account}
            <Button
              aria-label="Switch to {household.name}"
              loading={switching === household.id}
              disabled={switching !== null}
              onclick={() => void switchTo(household)}
            >
              Switch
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
        Members of {current.name}
      </Button>
      <Dialog
        bind:open={reviewing}
        title="Members of {current.name}"
        description="These roles apply to this household only. Server administration is separate."
      >
        <Members {ctx} readOnly />
        {#snippet actions()}
          <Button
            onclick={() => {
              reviewing = false;
            }}
          >
            Close
          </Button>
        {/snippet}
      </Dialog>
    {/if}
  </div>

  {#if mayCreate}
    <form class="form card" onsubmit={create}>
      <h3 class="type-heading">New household</h3>
      <TextField label="Household name" bind:value={name} required />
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
          Create household
        </Button>
      </div>
    </form>
  {/if}

  {#if current}
    <div class="card danger">
      <p class="type-body">
        Leaving ends your access to what {current.name} holds.
      </p>
      <div>
        <Button
          variant="danger"
          aria-label="Leave {current.name}"
          onclick={() => {
            leaving = true;
            refusal = null;
          }}
        >
          Leave
        </Button>
      </div>
    </div>
  {/if}
</Loaded>

<Dialog
  bind:open={leaving}
  title="Leave {current?.name ?? 'this household'}?"
  description={households.length > 1
    ? "You lose access to its content at once, and Stube switches you to another household."
    : "You lose access to its content at once. It is your only household, so you are signed out."}
>
  <p>
    Unless you join again, your private calendar, calendars that only you can
    see, your private contacts and your private task list are deleted after 30
    days. Nobody can read them until then. Calendars that you share stay for the
    people who can see them.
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
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void leave()}>
      Leave household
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
