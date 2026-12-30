<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    IconButton,
    Select,
    Spinner,
    tooOldToRepeat,
    unanswered,
  } from "@stube/ui";
  import {
    clientOf,
    ifMatch,
    isDenied,
    local,
    newKey,
    problemFrom,
    type Member,
    type Table,
    type TableGrantRole,
    type TableMember,
  } from "./client.ts";
  import { roleLabel } from "./model.ts";

  type Action =
    | { kind: "grant"; account: string; role: TableGrantRole }
    | { kind: "revoke"; account: string };

  let {
    ctx,
    table,
    onupdate,
    ondenied,
    onclose,
  }: {
    ctx: ModuleContext;
    table: Table;
    onupdate: (table: Table) => void;
    ondenied: (problem: ProblemError) => void;
    onclose: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  let base = $state.raw<Table>(untrack(() => table));
  let grants = $state.raw<TableMember[]>();
  let grantsLoading = $state(true);
  let grantsProblem = $state("");
  let roster = $state.raw<Member[]>();
  let rosterLoading = $state(true);
  let rosterProblem = $state("");
  let failed = $state("");
  let stale = $state(false);
  let busy = $state(false);
  let picked = $state<string>();
  let role = $state<TableGrantRole>("reader");
  let alive = true;
  let grantsGen = 0;
  let rosterGen = 0;

  const roleOptions = [
    { value: "reader" as const, label: roleLabel("reader") },
    { value: "editor" as const, label: roleLabel("editor") },
  ];

  function labelOf(member: Member): string {
    const duplicate = (roster ?? []).some(
      (other) =>
        other.id !== member.id && other.display_name === member.display_name,
    );
    return duplicate
      ? `${member.display_name} (${member.username})`
      : member.display_name;
  }

  const candidates = $derived.by(() => {
    const granted = new Set((grants ?? []).map((grant) => grant.account_id));
    return (roster ?? []).filter(
      (member) =>
        member.id !== ctx.session.accountId && !granted.has(member.id),
    );
  });
  const others = $derived(
    (roster ?? []).filter((member) => member.id !== ctx.session.accountId),
  );
  const personOptions = $derived(
    candidates.map((member) => ({
      value: member.id,
      label: labelOf(member),
    })),
  );
  const person = $derived(
    personOptions.some((option) => option.value === picked)
      ? picked
      : undefined,
  );

  function prepare(action: Action) {
    const id = local(base.id);
    const header = { ...newKey(), "If-Match": ifMatch(base.revision) };
    const started = Date.now();
    if (action.kind === "grant") {
      const body = { role: action.role };
      return {
        action,
        started,
        send: () =>
          client.PUT("/api/tables/v1/tables/{id}/members/{account}", {
            params: {
              path: { id, account: action.account },
              header,
            },
            body,
            signal: ctx.signal,
          }),
      };
    }
    return {
      action,
      started,
      send: () =>
        client.DELETE("/api/tables/v1/tables/{id}/members/{account}", {
          params: { path: { id, account: action.account }, header },
          signal: ctx.signal,
        }),
    };
  }

  let pending = $state.raw<ReturnType<typeof prepare>>();
  const locked = $derived(busy || pending !== undefined);

  function apply(next: Table) {
    base = next;
    onupdate(next);
  }

  function stopped(current?: number): boolean {
    return (
      !alive ||
      ctx.signal.aborted ||
      (current !== undefined && current !== grantsGen)
    );
  }

  function nameOf(account: string): string {
    const member = (roster ?? []).find((one) => one.id === account);
    return member === undefined ? account : labelOf(member);
  }

  async function loadGrants() {
    const current = ++grantsGen;
    grantsLoading = true;
    grantsProblem = "";
    try {
      const { data } = await client.GET("/api/tables/v1/tables/{id}/members", {
        params: { path: { id: local(base.id) } },
        signal: ctx.signal,
      });
      if (stopped(current)) return;
      grants = data.items;
    } catch (error) {
      if (stopped(current)) return;
      const problem = problemFrom(error, "Could not load sharing");
      if (isDenied(problem)) {
        ondenied(problem);
        return;
      }
      grantsProblem = problem.detail ?? problem.title;
    } finally {
      if (alive && current === grantsGen) grantsLoading = false;
    }
  }

  async function loadRoster() {
    const current = ++rosterGen;
    rosterLoading = true;
    rosterProblem = "";
    try {
      const { data } = await client.GET("/api/v1/household/members", {
        signal: ctx.signal,
      });
      if (!alive || current !== rosterGen || ctx.signal.aborted) return;
      roster = data.items;
    } catch (error) {
      if (!alive || current !== rosterGen || ctx.signal.aborted) return;
      const problem = problemFrom(error, "Could not load household members");
      roster = undefined;
      rosterProblem = problem.detail ?? problem.title;
    } finally {
      if (alive && current === rosterGen) rosterLoading = false;
    }
  }

  async function refreshAuthorized(): Promise<boolean> {
    const current = ++grantsGen;
    try {
      const { data: detail } = await client.GET("/api/tables/v1/tables/{id}", {
        params: { path: { id: local(base.id) } },
        signal: ctx.signal,
      });
      if (stopped(current)) return true;
      if (detail.role !== "owner") {
        apply(detail);
        stale = false;
        failed = "";
        onclose();
        return true;
      }
      const { data: list } = await client.GET(
        "/api/tables/v1/tables/{id}/members",
        {
          params: { path: { id: local(base.id) } },
          signal: ctx.signal,
        },
      );
      if (stopped(current)) return true;
      apply(detail);
      grants = list.items;
      grantsProblem = "";
      stale = false;
      failed = "";
      return true;
    } catch (error) {
      if (stopped(current)) return true;
      const problem = problemFrom(error, "Could not refresh sharing");
      if (isDenied(problem)) {
        ondenied(problem);
        return false;
      }
      stale = true;
      const reason = problem.detail ?? problem.title;
      failed =
        reason === ""
          ? "Sharing could not be refreshed."
          : `Sharing could not be refreshed. ${reason}`;
      return false;
    }
  }

  async function reload() {
    if (busy) return;
    busy = true;
    failed = "";
    try {
      await refreshAuthorized();
    } finally {
      if (alive) busy = false;
    }
  }

  async function execute(action: Action) {
    if (busy) return;
    failed = "";
    if (pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      failed =
        "This change is too old to repeat. Review who has access and try again.";
      return;
    }
    const request = pending ?? (pending = prepare(action));
    busy = true;
    try {
      await request.send();
      if (stopped()) return;
      pending = undefined;
      picked = undefined;
      role = "reader";
      await refreshAuthorized();
    } catch (error) {
      if (stopped()) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        failed =
          "Could not change sharing. Check your connection and try again.";
      } else if (isDenied(problem)) {
        pending = undefined;
        ondenied(problem);
      } else if (problem.status === 412) {
        pending = undefined;
        const ok = await refreshAuthorized();
        if (ok && !stopped())
          failed =
            "Someone else changed this table. The latest sharing settings are shown; try again.";
      } else if (!unanswered(problem)) {
        pending = undefined;
        const details = problem.errors.map(({ detail }) => detail).join(" ");
        failed = details !== "" ? details : (problem.detail ?? problem.title);
      } else {
        failed =
          "Could not confirm the change. Try again: it is made only once.";
      }
    } finally {
      if (alive) busy = false;
    }
  }

  onMount(() => {
    alive = true;
    void loadGrants();
    void loadRoster();
  });

  onDestroy(() => {
    alive = false;
    grantsGen++;
    rosterGen++;
  });
</script>

<Dialog
  locked={busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  title={`Share “${base.title}”`}
  description="People you share with can see this table. Editors can also change its rows."
>
  {#if stale}
    <div class="problem">
      <p role="alert">{failed}</p>
      <Button loading={busy} disabled={busy} onclick={() => void reload()}>
        Reload
      </Button>
    </div>
  {:else if grantsLoading && grants === undefined}
    <div class="center"><Spinner label="Loading sharing" /></div>
  {:else if grantsProblem && grants === undefined}
    <div class="problem">
      <p role="alert">{grantsProblem}</p>
      <Button size="sm" onclick={() => void loadGrants()}>Try again</Button>
    </div>
  {:else}
    <div class="sharing">
      {#if grants !== undefined && grants.length > 0}
        <ul class="grants" aria-label="People with access">
          {#each grants as grant (grant.account_id)}
            {@const who = nameOf(grant.account_id)}
            <li>
              <span class="who">{who}</span>
              <Select
                label={`Access for ${who}`}
                hideLabel
                options={roleOptions}
                value={grant.role}
                disabled={locked}
                onchange={(next: TableGrantRole) => {
                  void execute({
                    kind: "grant",
                    account: grant.account_id,
                    role: next,
                  });
                }}
              />
              <IconButton
                label={`Remove access for ${who}`}
                icon="close"
                size="sm"
                disabled={locked}
                onclick={() => {
                  void execute({ kind: "revoke", account: grant.account_id });
                }}
              />
            </li>
          {/each}
        </ul>
      {:else}
        <p class="note">Only you can see this table.</p>
      {/if}

      {#if rosterLoading && roster === undefined}
        <p class="note">Loading household members…</p>
      {:else if rosterProblem}
        <div class="problem">
          <p role="alert">{rosterProblem}</p>
          <Button size="sm" onclick={() => void loadRoster()}>
            Reload members
          </Button>
        </div>
      {:else if personOptions.length > 0}
        <div class="add">
          <Select
            label="Person"
            placeholder="Choose person"
            options={personOptions}
            value={person}
            disabled={locked}
            onchange={(id: string) => {
              picked = id;
            }}
          />
          <Select
            label="Access"
            options={roleOptions}
            bind:value={role}
            disabled={locked}
          />
          <Button
            variant="primary"
            disabled={locked || person === undefined}
            onclick={() => {
              if (person !== undefined)
                void execute({ kind: "grant", account: person, role });
            }}
          >
            Share
          </Button>
        </div>
      {:else if roster !== undefined}
        <p class="note">
          {others.length === 0
            ? "No one else is in the household."
            : "Everyone in the household already has access."}
        </p>
      {/if}

      {#if failed}
        <div class="problem">
          <p role="alert">{failed}</p>
          {#if pending && !busy}
            <Button
              size="sm"
              onclick={() => pending && void execute(pending.action)}
            >
              Try again
            </Button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
  {#snippet actions()}
    <Button variant="primary" disabled={busy} onclick={onclose}>Done</Button>
  {/snippet}
</Dialog>

<style>
  .sharing {
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  .grants {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .grants li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2);
  }
  .who {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .add {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
    align-items: end;
    gap: var(--space-2);
    min-width: 0;
  }
  .add :global(.select) {
    min-width: 0;
  }
  @media (max-width: 480px) {
    .add {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .problem {
    display: grid;
    gap: var(--space-2);
    justify-items: start;
  }
  .problem p {
    margin: 0;
    color: var(--danger);
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-6);
  }
</style>
