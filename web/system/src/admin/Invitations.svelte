<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Select, TextField } from "@stube/ui";
  import { asProblem, call, listAll } from "../api.ts";
  import { dateTime } from "../format.ts";
  import Loaded from "../Loaded.svelte";
  import type { CreatedInvitation, Invitation } from "./api.ts";
  import { ROLE_LABELS, type Role, roleOptions } from "./roles.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const roles = $derived(roleOptions(ctx.session.role));
  const VALIDITY = [
    { value: "1", label: "1 day" },
    { value: "7", label: "7 days" },
    { value: "30", label: "30 days" },
  ] as const;

  let invitations: Invitation[] = $state([]);
  let role: Role = $state("member");
  let days: (typeof VALIDITY)[number]["value"] = $state("7");
  /** Kept until the invitation is created, so trying again cannot create a second one. */
  let key = crypto.randomUUID();
  let created: CreatedInvitation | null = $state(null);
  let creating = $state(false);
  let failure: string | null = $state(null);
  let revoking: ReadonlySet<string> = $state(new Set());

  async function load(): Promise<void> {
    invitations = await listAll<Invitation>(
      ctx.api,
      "/household/invitations",
      ctx.signal,
    );
  }

  async function create(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (creating) return;
    creating = true;
    failure = null;
    try {
      const { data } = await call<CreatedInvitation>(
        ctx.api,
        "POST",
        "/household/invitations",
        {
          body: { role, expires_in_days: Number(days) },
          idempotencyKey: key,
          signal: ctx.signal,
        },
      );
      key = crypto.randomUUID();
      created = data;
      const { url: _, ...pending } = data;
      invitations = [
        pending,
        ...invitations.filter((i) => i.id !== pending.id),
      ];
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      creating = false;
    }
  }

  async function copy(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(url);
      ctx.toast("Link copied.");
    } catch {
      ctx.toast("The link could not be copied. Select it and copy it.", {
        kind: "error",
      });
    }
  }

  async function revoke(invitation: Invitation): Promise<void> {
    revoking = new Set([...revoking, invitation.id]);
    failure = null;
    try {
      await call(
        ctx.api,
        "DELETE",
        `/household/invitations/${encodeURIComponent(invitation.id)}`,
        { signal: ctx.signal },
      );
      invitations = invitations.filter((i) => i.id !== invitation.id);
      ctx.toast("Invitation revoked.");
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      revoking = new Set([...revoking].filter((id) => id !== invitation.id));
    }
  }
</script>

<h2 class="type-title">Invitations</h2>
<Loaded {load}>
  {#if created}
    <div class="created">
      <TextField
        label="Invitation link"
        value={created.url}
        readonly
        description="Shown only now. Send it to the person you invite."
      />
      <div class="actions">
        <Button variant="primary" onclick={() => void copy(created?.url ?? "")}>
          Copy link
        </Button>
        <Button
          onclick={() => {
            created = null;
          }}
        >
          Done
        </Button>
      </div>
    </div>
  {:else}
    <form class="form" onsubmit={create}>
      <Select
        label="Role"
        options={roles}
        bind:value={role}
        onchange={() => {
          key = crypto.randomUUID();
        }}
      />
      <Select
        label="Valid for"
        options={VALIDITY}
        bind:value={days}
        onchange={() => {
          key = crypto.randomUUID();
        }}
      />
      <div>
        <Button type="submit" variant="primary" loading={creating}>
          Create link
        </Button>
      </div>
    </form>
  {/if}
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}

  <h3 class="type-heading">Pending</h3>
  {#if invitations.length === 0}
    <p class="muted">No pending invitations.</p>
  {:else}
    <ul class="list" aria-label="Pending invitations">
      {#each invitations as invitation (invitation.id)}
        <li class="row">
          <div class="text">
            <span class="type-body-strong">{ROLE_LABELS[invitation.role]}</span>
            <span class="type-meta muted">
              Expires {dateTime(ctx.session, invitation.expires_at)} · used {invitation.uses}
              of {invitation.max_uses}
            </span>
          </div>
          <Button
            loading={revoking.has(invitation.id)}
            aria-label="Revoke {invitation.role} invitation"
            onclick={() => void revoke(invitation)}
          >
            Revoke
          </Button>
        </li>
      {/each}
    </ul>
  {/if}
</Loaded>

<style>
  .form,
  .created {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 28rem;
  }

  .actions {
    display: flex;
    gap: var(--space-2);
  }

  h3 {
    margin-block: var(--space-6) var(--space-2);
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

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin-block-start: var(--space-3);
    color: var(--danger);
  }
</style>
