<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, listAll } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import type { Member } from "./api.ts";
  import { grantable, ROLE_LABELS, type Role, roleOptions } from "./roles.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  const options = $derived(roleOptions(ctx.session.role));
  const manageable = (m: Member) =>
    m.id !== ctx.session.accountId &&
    grantable(ctx.session.role).includes(m.role);

  let members: Member[] = $state([]);
  /** Roles as the server last confirmed them, to undo a refused change. */
  const confirmed: Record<string, Role> = {};
  /** Members whose role change is on its way; their role waits for the answer. */
  const changing = new SvelteSet<string>();
  let failure: string | null = $state(null);
  /** The member whose removal waits for confirmation. */
  let removing: Member | null = $state(null);
  let busy = $state(false);

  const path = (m: Member) => `/household/members/${encodeURIComponent(m.id)}`;

  async function load(): Promise<void> {
    members = await listAll<Member>(ctx.api, "/household/members", ctx.signal);
    for (const m of members) confirmed[m.id] = m.role;
  }

  async function changeRole(member: Member, role: Role): Promise<void> {
    changing.add(member.id);
    failure = null;
    try {
      await call(ctx.api, "PATCH", path(member), {
        body: { role },
        signal: ctx.signal,
      });
      confirmed[member.id] = role;
      ctx.toast(`${member.display_name}'s role is now ${ROLE_LABELS[role]}.`);
    } catch (error) {
      member.role = confirmed[member.id] ?? member.role;
      failure = asProblem(error).title;
    } finally {
      changing.delete(member.id);
    }
  }

  async function remove(): Promise<void> {
    const member = removing;
    if (!member || busy) return;
    busy = true;
    failure = null;
    try {
      await call(ctx.api, "DELETE", path(member), { signal: ctx.signal });
      members = members.filter((m) => m.id !== member.id);
      ctx.toast(`${member.display_name} was removed.`);
    } catch (error) {
      failure = asProblem(error).title;
    } finally {
      busy = false;
      // The person may have cancelled and opened another member's confirmation meanwhile.
      if (removing === member) removing = null;
    }
  }
</script>

<h2 class="type-title">Members</h2>
<Loaded {load}>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
  <ul class="list">
    {#each members as member (member.id)}
      <li class="row">
        <div class="text">
          <span class="type-body-strong">{member.display_name}</span>
          <span class="type-meta muted">
            {[member.username, member.email].filter(Boolean).join(" · ")}
          </span>
        </div>
        {#if manageable(member)}
          <div class="role">
            <Select
              label="Role of {member.display_name}"
              hideLabel
              {options}
              bind:value={member.role}
              disabled={changing.has(member.id)}
              onchange={(role: Role) => void changeRole(member, role)}
            />
          </div>
          <Button
            aria-label="Remove {member.display_name}"
            onclick={() => {
              removing = member;
            }}
          >
            Remove
          </Button>
        {:else}
          <span class="type-meta">
            {ROLE_LABELS[member.role]}{member.id === ctx.session.accountId
              ? " (you)"
              : ""}
          </span>
        {/if}
      </li>
    {/each}
  </ul>
</Loaded>

<Dialog
  bind:open={
    () => removing !== null,
    (open) => {
      if (!open) removing = null;
    }
  }
  title="Remove {removing?.display_name ?? ''}?"
  description="They lose access to this household at once."
>
  {#snippet actions()}
    <Button
      onclick={() => {
        removing = null;
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      Remove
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

  .role {
    inline-size: 10rem;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
