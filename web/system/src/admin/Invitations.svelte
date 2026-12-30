<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { SvelteSet } from "svelte/reactivity";
  import { Button, Select, TextField } from "@stube/ui";
  import { apiClient, asProblem, copyText, RetryKey } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { CreatedInvitation, Invitation } from "./api.ts";
  import { type Role, roleName, roleOptions } from "./roles.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();

  let { ctx }: { ctx: ModuleContext } = $props();

  const roles = $derived(roleOptions(ctx.session.role, t.roles));
  const VALIDITY = [
    { value: "1", label: t.invitations.days(1) },
    { value: "7", label: t.invitations.days(7) },
    { value: "30", label: t.invitations.days(30) },
  ] as const;

  let invitations: Invitation[] = $state([]);
  let role: Role = $state("member");
  let days: (typeof VALIDITY)[number]["value"] = $state("7");
  const retry = new RetryKey();
  let created: CreatedInvitation | null = $state(null);
  let creating = $state(false);
  let failure: string | null = $state(null);
  const revoking = new SvelteSet<string>();

  async function load(): Promise<void> {
    invitations = (
      await apiClient(ctx.api).GET("/api/v1/household/invitations", {
        signal: ctx.signal,
      })
    ).data.items;
  }

  async function create(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (creating) return;
    creating = true;
    failure = null;
    const sent = role;
    const body = { role: sent, expires_in_days: Number(days) };
    try {
      const { data } = await apiClient(ctx.api).POST(
        "/api/v1/household/invitations",
        {
          params: { header: { "Idempotency-Key": retry.for(body) } },
          body,
          signal: ctx.signal,
        },
      );
      retry.settle();
      created = data;
      // Uses default to one; the request sends no other count.
      const pending: Invitation = {
        id: data.id,
        role: sent,
        expires_at: data.expires_at,
        max_uses: 1,
        uses: 0,
        created_at: new Date().toISOString(),
      };
      invitations = [
        pending,
        ...invitations.filter((i) => i.id !== pending.id),
      ];
    } catch (error) {
      const problem = asProblem(error);
      failure = problem.title;
      retry.settle(problem);
    } finally {
      creating = false;
    }
  }

  const copy = (url: string) =>
    copyText(ctx, url, {
      copied: t.invitations.copied,
      failed: t.invitations.copyFailed,
    });

  async function revoke(invitation: Invitation): Promise<void> {
    revoking.add(invitation.id);
    failure = null;
    try {
      await apiClient(ctx.api).DELETE("/api/v1/household/invitations/{id}", {
        params: { path: { id: invitation.id } },
        signal: ctx.signal,
      });
      invitations = invitations.filter((i) => i.id !== invitation.id);
      if (created?.id === invitation.id) created = null;
      ctx.toast(t.invitations.revoked);
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      revoking.delete(invitation.id);
    }
  }
</script>

<h2 class="type-title">{t.admin.sections.invitations}</h2>
<p class="intro">{t.admin.intros.invitations}</p>
<Loaded {load}>
  <div class="card">
    {#if created}
      <div class="created">
        <TextField
          label={t.invitations.link}
          value={created.url}
          readonly
          description={t.invitations.once}
        />
        <div class="actions">
          <Button
            variant="primary"
            onclick={() => void copy(created?.url ?? "")}
          >
            {t.invitations.copy}
          </Button>
          <Button
            onclick={() => {
              created = null;
            }}
          >
            {t.common.done}
          </Button>
        </div>
      </div>
    {:else}
      <form class="form" onsubmit={create}>
        <Select label={t.invitations.role} options={roles} bind:value={role} />
        <Select
          label={t.invitations.validFor}
          options={VALIDITY}
          bind:value={days}
        />
        <div>
          <Button type="submit" variant="primary" loading={creating}>
            {t.invitations.create}
          </Button>
        </div>
      </form>
    {/if}
    {#if failure}
      <p class="error" role="alert">{failure}</p>
    {/if}
  </div>

  <div class="card">
    <h3 class="type-heading">{t.invitations.pending}</h3>
    {#if invitations.length === 0}
      <p class="muted">{t.invitations.none}</p>
    {:else}
      <ul class="list" aria-label={t.invitations.list}>
        {#each invitations as invitation (invitation.id)}
          <li class="row">
            <div class="text">
              <span class="name">
                {roleName(invitation.role, t.roles)}
              </span>
              <span class="type-meta muted">
                {t.invitations.state(
                  dateTime(ctx.session, invitation.expires_at),
                  invitation.uses,
                  invitation.max_uses,
                )}
              </span>
            </div>
            <Button
              loading={revoking.has(invitation.id)}
              aria-label={t.invitations.revokeOne(
                roleName(invitation.role, t.roles),
                dateTime(ctx.session, invitation.expires_at),
              )}
              onclick={() => void revoke(invitation)}
            >
              {t.invitations.revoke}
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</Loaded>

<style>
  .form,
  .created {
    display: grid;
    gap: var(--space-4);
  }

  .actions {
    display: flex;
    gap: var(--space-2);
  }

  p {
    margin: 0;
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
    justify-content: space-between;
    padding-block: var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .text {
    display: grid;
    gap: var(--space-1);
  }

  .name {
    font: var(--type-body-strong);
  }

  .text .type-meta {
    font: var(--type-meta);
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
