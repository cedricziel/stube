<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, Dialog, Select } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { asProblem, call, explain, listAll } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import { texts } from "../texts/index.ts";
  import type { Household, Member } from "./api.ts";
  import { grantable, ROLE_LABELS, type Role, roleOptions } from "./roles.ts";

  let { ctx, readOnly = false }: { ctx: ModuleContext; readOnly?: boolean } =
    $props();

  const t = texts();
  /** A role in words: in Settings its language, in Admin still English. */
  const roleOf = ({ id, role }: Member) => {
    const mine = id === ctx.session.accountId;
    if (!readOnly) return ROLE_LABELS[role] + (mine ? " (you)" : "");
    return mine ? t.roles.yours(t.roles[role]) : t.roles[role];
  };

  const options = $derived(roleOptions(ctx.session.role));
  const manageable = (m: Member) =>
    !readOnly &&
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
  /** The member whose sign-out waits for confirmation. */
  let signingOut: Member | null = $state(null);
  let revokeCredentials = $state(false);
  let refusal: string | null = $state(null);
  let household = $state("this household");
  let busy = $state(false);

  const path = (m: Member) => `/household/members/${encodeURIComponent(m.id)}`;

  async function load(): Promise<void> {
    const roster = listAll<Member>(ctx.api, "/household/members", ctx.signal);
    if (readOnly) {
      members = await roster;
      return;
    }
    const [list, name] = await Promise.all([
      roster,
      call<Household>(ctx.api, "GET", "/household", {
        signal: ctx.signal,
      }).then(
        ({ data }) => data.name,
        // Only wording: the list works without it.
        () => household,
      ),
    ]);
    members = list;
    household = name;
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

  async function signOut(): Promise<void> {
    const member = signingOut;
    if (!member || busy) return;
    busy = true;
    refusal = null;
    try {
      await call(ctx.api, "POST", `${path(member)}/sign-out`, {
        body: { revoke_app_credentials: revokeCredentials },
        signal: ctx.signal,
      });
      ctx.toast(`${member.display_name} was signed out.`);
      if (signingOut === member) signingOut = null;
    } catch (error) {
      if (signingOut === member) refusal = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

{#if !readOnly}<h2 class="type-title">Members</h2>{/if}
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
            {[member.username, !readOnly && member.email]
              .filter(Boolean)
              .join(" · ")}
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
          <!-- A service account never signs in, so it could not come back. -->
          {#if member.kind !== "service"}
            <Button
              aria-label="Sign out {member.display_name}"
              onclick={() => {
                revokeCredentials = false;
                refusal = null;
                signingOut = member;
              }}
            >
              Sign out
            </Button>
          {/if}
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
            {roleOf(member)}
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
  description="They lose access to this household at once. Unless they join again, their private calendar, any calendars that only they can see, their private contacts and their private task list are deleted after 30 days. Any calendars that they share stay for the people who can see them."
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

<Dialog
  bind:open={
    () => signingOut !== null,
    (open) => {
      if (!open) signingOut = null;
    }
  }
  title="Sign out {signingOut?.display_name ?? ''}?"
  description="Browsers, apps and connected devices such as phone backup lose access to {household} until {signingOut?.display_name ??
    ''} signs in again. Other households are not affected."
>
  <div class="choices">
    <Checkbox
      label="Also revoke app passwords and access tokens for {household}"
      description="Otherwise they keep working."
      bind:checked={revokeCredentials}
    />
    {#if refusal}
      <p class="error" role="alert">{refusal}</p>
    {/if}
  </div>
  {#snippet actions()}
    <Button
      onclick={() => {
        signingOut = null;
      }}
    >
      Cancel
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void signOut()}>
      Sign out
    </Button>
  {/snippet}
</Dialog>

<style>
  .choices {
    display: grid;
    gap: var(--space-3);
  }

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
    /* On a phone the controls move below the name. */
    flex: 1 1 14rem;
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
