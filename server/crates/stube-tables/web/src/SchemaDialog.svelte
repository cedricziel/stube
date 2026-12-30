<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    Select,
    TextField,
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
    type Field,
    type FieldKind,
    type Table,
  } from "./client.ts";
  import { kindLabel } from "./model.ts";

  type Mode =
    | { kind: "rename-table" }
    | { kind: "add-field" }
    | { kind: "rename-field"; field: Field };

  let {
    ctx,
    table,
    mode,
    ondone,
    ondenied,
    onclose,
  }: {
    ctx: ModuleContext;
    table: Table;
    mode: Mode;
    ondone: (table: Table) => void;
    ondenied: (problem: ProblemError) => void;
    onclose: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  let base = $state.raw<Table>(untrack(() => table));
  let alive = true;
  let name = $state(
    untrack(() =>
      mode.kind === "rename-table"
        ? table.title
        : mode.kind === "rename-field"
          ? mode.field.name
          : "",
    ),
  );
  let kind = $state<FieldKind>("text");
  let failed = $state("");
  let refused = $state.raw<ProblemError>();
  let busy = $state(false);
  let reloading = $state(false);
  let conflict = $state(false);
  let newer = $state<string>();

  const options = [
    { value: "text" as const, label: kindLabel("text") },
    { value: "decimal" as const, label: kindLabel("decimal") },
    { value: "date" as const, label: kindLabel("date") },
    { value: "boolean" as const, label: kindLabel("boolean") },
  ];

  const title = $derived(
    mode.kind === "rename-table"
      ? "Rename table"
      : mode.kind === "add-field"
        ? "Add column"
        : "Rename column",
  );
  const description = $derived(
    mode.kind === "rename-table"
      ? "Only the name changes. The rows stay as they are."
      : mode.kind === "add-field"
        ? "Existing rows leave the new column blank. Its type cannot be changed later."
        : "Existing values stay with this column.",
  );
  const nameLabel = $derived(
    mode.kind === "rename-table" ? "Table name" : "Column name",
  );
  const action = $derived(mode.kind === "add-field" ? "Add" : "Save");
  const unchanged = $derived(
    mode.kind === "rename-table"
      ? name.trim() === base.title
      : mode.kind === "rename-field"
        ? name.trim() ===
          (base.fields.find((field) => field.id === mode.field.id)?.name ?? "")
        : false,
  );

  function prepare() {
    const id = local(base.id);
    const label = name.trim();
    const key = newKey();
    const header = { ...key, "If-Match": ifMatch(base.revision) };
    if (mode.kind === "rename-table")
      return {
        started: Date.now(),
        send: () =>
          client.PATCH("/api/tables/v1/tables/{id}", {
            params: { path: { id }, header },
            body: { title: label },
            signal: ctx.signal,
          }),
      };
    if (mode.kind === "add-field")
      return {
        started: Date.now(),
        send: () =>
          client.POST("/api/tables/v1/tables/{id}/fields", {
            params: { path: { id }, header },
            body: { name: label, kind },
            signal: ctx.signal,
          }),
      };
    return {
      started: Date.now(),
      send: () =>
        client.PATCH("/api/tables/v1/tables/{id}/fields/{field}", {
          params: {
            path: { id, field: local(mode.field.id) },
            header,
          },
          body: { name: label },
          signal: ctx.signal,
        }),
    };
  }

  let pending = $state.raw<ReturnType<typeof prepare>>();

  async function save() {
    if (busy || reloading || conflict) return;
    if (!name.trim()) {
      failed =
        mode.kind === "rename-table"
          ? "Enter a table name."
          : "Enter a column name.";
      return;
    }
    failed = "";
    refused = undefined;
    if (pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      failed =
        "This save is too old to repeat, and may have worked. Reload the table before saving again.";
      return;
    }
    const request = pending ?? (pending = prepare());
    busy = true;
    try {
      const { data } = await request.send();
      if (!alive || ctx.signal.aborted) return;
      pending = undefined;
      ondone(data);
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        failed = "Could not save. Check your connection and try again.";
      } else if (isDenied(problem)) {
        pending = undefined;
        ondenied(problem);
      } else if (problem.status === 412) {
        pending = undefined;
        conflict = true;
        newer = undefined;
        failed =
          "Someone else changed this table. Reload the newer version to review your change; it is still here.";
      } else if (!unanswered(error)) {
        pending = undefined;
        refused = problem;
        const details = problem.errors.map(({ detail }) => detail).join(" ");
        failed = details !== "" ? details : (problem.detail ?? problem.title);
      } else {
        failed =
          "Could not confirm the save. Try again: this change is made only once.";
      }
    } finally {
      if (alive) busy = false;
    }
  }

  function rebase(fresh: Table) {
    const old = base;
    if (mode.kind === "rename-table") {
      if (name.trim() === old.title) name = fresh.title;
      else if (fresh.title !== old.title && fresh.title !== name.trim())
        newer = `Now “${fresh.title}” in the saved table.`;
      else newer = undefined;
    } else if (mode.kind === "rename-field") {
      const before = old.fields.find((field) => field.id === mode.field.id);
      const after = fresh.fields.find((field) => field.id === mode.field.id);
      if (after !== undefined) {
        if (before === undefined || name.trim() === before.name)
          name = after.name;
        else if (after.name !== before.name && after.name !== name.trim())
          newer = `Now “${after.name}” in the saved table.`;
        else newer = undefined;
      } else newer = undefined;
    } else {
      newer = undefined;
    }
    base = fresh;
    pending = undefined;
    conflict = false;
    failed = "";
    refused = undefined;
  }

  async function reload() {
    if (reloading || busy) return;
    reloading = true;
    failed = "";
    refused = undefined;
    try {
      const { data } = await client.GET("/api/tables/v1/tables/{id}", {
        params: { path: { id: local(base.id) } },
        signal: ctx.signal,
      });
      if (!alive || ctx.signal.aborted) return;
      rebase(data);
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = problemFrom(error, "Could not reload the table");
      if (isDenied(problem)) {
        ondenied(problem);
        return;
      }
      const details = problem.errors.map(({ detail }) => detail).join(" ");
      failed = details !== "" ? details : (problem.detail ?? problem.title);
    } finally {
      if (alive) reloading = false;
    }
  }

  onDestroy(() => {
    alive = false;
  });
</script>

<Dialog
  locked={busy || reloading}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  {title}
  {description}
>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void save();
    }}
  >
    <fieldset disabled={busy || pending !== undefined || reloading}>
      <div class="form">
        <TextField
          label={nameLabel}
          bind:value={name}
          maxlength={256}
          autocomplete="off"
          description={newer}
          pointer={mode.kind === "rename-table" ? "/title" : "/name"}
          problem={refused}
          oninput={() => {
            newer = undefined;
          }}
        />
        {#if mode.kind === "add-field"}
          <Select label="Type" {options} bind:value={kind} />
        {/if}
      </div>
    </fieldset>
    {#if failed}<p role="alert">{failed}</p>{/if}
  </form>
  {#snippet actions()}
    <Button
      disabled={busy || reloading}
      onclick={() => {
        onclose();
      }}
    >
      {pending && !busy ? "Close" : "Cancel"}
    </Button>
    {#if conflict}
      <Button
        variant="primary"
        loading={reloading}
        disabled={busy}
        onclick={() => void reload()}
      >
        Reload
      </Button>
    {:else}
      <Button
        variant="primary"
        loading={busy || reloading}
        disabled={!name.trim() || (pending === undefined && unchanged)}
        onclick={() => void save()}
      >
        {pending && !busy ? "Try again" : action}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .form {
    display: grid;
    gap: var(--space-4);
    min-width: 0;
  }
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }
  p {
    margin: var(--space-3) 0 0;
    color: var(--danger);
  }
</style>
