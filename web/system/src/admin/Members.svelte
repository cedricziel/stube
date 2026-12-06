<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select } from "@stube/ui";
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
  let failure: string | null = $state(null);
  let removing: Member | null = $state(null);
  let confirmOpen = $state(false);
  let busy = $state(false);

  const path = (m: Member) => `/household/members/${encodeURIComponent(m.id)}`;

  async function load(): Promise<void> {
    members = await listAll<Member>(ctx.api, "/household/members", ctx.signal);
    for (const m of members) confirmed[m.id] = m.role;
  }

  async function changeRole(member: Member, role: Role): Promise<void> {
    failure = null;
    try {
      await call(ctx.api, "PATCH", path(member), {
        body: { role },
        signal: ctx.signal,
      });
      confirmed[member.id] = role;
      ctx.toast(
        `${member.display_name} is now ${role === "admin" || role === "owner" ? "an" : "a"} ${role}.`,
      );
    } catch (error) {
      member.role = confirmed[member.id] ?? member.role;
      failure = asProblem(error).title;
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
      confirmOpen = false;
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
              {options}
              bind:value={member.role}
              onchange={(role: Role) => void changeRole(member, role)}
            />
          </div>
          <Button
            aria-label="Remove {member.display_name}"
            onclick={() => {
              removing = member;
              confirmOpen = true;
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
  bind:open={confirmOpen}
  title="Remove {removing?.display_name ?? ''}?"
  description="They lose access to this household at once."
>
  {#snippet actions()}
    <Button
      onclick={() => {
        confirmOpen = false;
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

  /* The row names the member; the label stays for assistive technology. */
  .role :global(.label) {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
