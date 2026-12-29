<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Checkbox, Dialog, Select } from "@stube/ui";
  import { SvelteSet } from "svelte/reactivity";
  import { apiClient, asProblem, explain } from "../api.ts";
  import Loaded from "../Loaded.svelte";
  import HouseholdName from "./HouseholdName.svelte";
  import { adminTexts } from "../texts/admin/index.ts";
  import { texts } from "../texts/index.ts";
  import type { Schemas } from "../api.ts";
  import { grantable, type Role, roleName, roleOptions } from "./roles.ts";

  /** The household grants no role but these. */
  type Member = Schemas["HouseholdMember"] & { role: Role };

  let { ctx, readOnly = false }: { ctx: ModuleContext; readOnly?: boolean } =
    $props();

  const t = adminTexts();
  /** From the texts of Settings, which shows the list too. */
  const { roles } = texts();
  const roleOf = ({ id, role }: Member) =>
    id === ctx.session.accountId
      ? roles.yours(roleName(role, roles))
      : roleName(role, roles);

  const options = $derived(roleOptions(ctx.session.role, roles));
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
  let household = $state(t.members.thisHousehold);
  let busy = $state(false);

  async function load(): Promise<void> {
    const roster = apiClient(ctx.api)
      .GET("/api/v1/household/members", { signal: ctx.signal })
      .then(({ data }) => data.items as Member[]);
    if (readOnly) {
      members = await roster;
      return;
    }
    const [list, name] = await Promise.all([
      roster,
      apiClient(ctx.api)
        .GET("/api/v1/household", { signal: ctx.signal })
        .then(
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
      await apiClient(ctx.api).PATCH("/api/v1/household/members/{id}", {
        params: { path: { id: member.id } },
        body: { role },
        signal: ctx.signal,
      });
      confirmed[member.id] = role;
      ctx.toast(t.members.roleChanged(member.display_name, roles[role]));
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
      await apiClient(ctx.api).DELETE("/api/v1/household/members/{id}", {
        params: { path: { id: member.id } },
        signal: ctx.signal,
      });
      members = members.filter((m) => m.id !== member.id);
      ctx.toast(t.members.removed(member.display_name));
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
      await apiClient(ctx.api).POST("/api/v1/household/members/{id}/sign-out", {
        params: { path: { id: member.id } },
        body: { revoke_app_credentials: revokeCredentials },
        signal: ctx.signal,
      });
      ctx.toast(t.members.signedOut(member.display_name));
      if (signingOut === member) signingOut = null;
    } catch (error) {
      if (signingOut === member) refusal = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

{#if !readOnly}
  <h2 class="type-title">{t.admin.sections.members}</h2>
  <HouseholdName
    {ctx}
    onrenamed={(name: string) => {
      household = name;
    }}
  />
{/if}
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
              label={t.members.roleOf(member.display_name)}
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
              aria-label={t.members.signOutOne(member.display_name)}
              onclick={() => {
                revokeCredentials = false;
                refusal = null;
                signingOut = member;
              }}
            >
              {t.members.signOut}
            </Button>
          {/if}
          <Button
            aria-label={t.members.removeOne(member.display_name)}
            onclick={() => {
              removing = member;
            }}
          >
            {t.members.remove}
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
  title={t.members.removeQuestion(removing?.display_name ?? "")}
  description={t.members.removeEffect}
>
  {#snippet actions()}
    <Button
      onclick={() => {
        removing = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void remove()}>
      {t.members.remove}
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
  title={t.members.signOutQuestion(signingOut?.display_name ?? "")}
  description={t.members.signOutEffect(
    household,
    signingOut?.display_name ?? "",
  )}
>
  <div class="choices">
    <Checkbox
      label={t.members.revokeToo(household)}
      description={t.members.revokeTooAdvice}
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
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void signOut()}>
      {t.members.signOut}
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
    inline-size: 12rem;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
