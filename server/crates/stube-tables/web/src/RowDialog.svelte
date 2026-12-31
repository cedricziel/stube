<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Checkbox,
    Dialog,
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
    type Cell,
    type Field,
    type Row,
    type RowDone,
    type Table,
  } from "./client.ts";
  import { displayCell } from "./model.ts";
  import { texts } from "./texts/index.ts";

  interface FieldDraft {
    field: Field;
    text: string;
    checked: boolean;
  }

  let {
    ctx,
    table,
    row,
    ondone,
    ondenied,
    onclose,
  }: {
    ctx: ModuleContext;
    table: Table;
    row: Row | undefined;
    ondone: (done: RowDone) => void;
    ondenied: (problem: ProblemError) => void;
    onclose: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  const t = texts();
  let base = $state.raw<Row | undefined>(untrack(() => row));
  let alive = true;
  let busy = $state(false);
  let removing = $state(false);
  let reloading = $state(false);
  let confirming = $state(false);
  let conflict = $state(false);
  let failed = $state("");
  let refused = $state.raw<ProblemError>();
  let newer = $state.raw<Record<string, string>>({});
  /** What is wrong with a typed value, by field, before anything is sent. */
  let mistyped = $state.raw<Record<string, string>>({});
  const editable = $derived(table.role === "owner" || table.role === "editor");

  /** What stands in the field; a date field takes a date only as it is stored. */
  const textOf = (cell: Cell | undefined): string =>
    cell?.kind === "date" ? cell.value : displayCell(cell);
  const checkedOf = (cell: Cell | undefined): boolean =>
    cell?.kind === "boolean" ? cell.value : false;

  let drafts = $state<FieldDraft[]>(
    untrack(() =>
      table.fields.map((field) => {
        const cell = base?.cells[field.id];
        return {
          field,
          text: textOf(cell),
          checked: checkedOf(cell),
        };
      }),
    ),
  );

  /** The text to store. One that `problemOf` refuses stays as it was typed. */
  function storedText({ field, text }: FieldDraft): string {
    if (field.kind === "text") return text;
    const typed = text.trim();
    if (field.kind !== "decimal") return typed;
    const read = t.values.typedDecimal(typed);
    return "value" in read ? read.value : typed;
  }

  function problemOf({ field, text }: FieldDraft): string | undefined {
    if (field.kind !== "decimal") return undefined;
    const read = t.values.typedDecimal(text.trim());
    return "problem" in read ? read.problem : undefined;
  }

  function cellOf(item: FieldDraft): Cell | null | undefined {
    const { field } = item;
    const current = base;
    if (field.kind === "boolean") {
      if (current === undefined)
        return { kind: "boolean", value: item.checked };
      const old = current.cells[field.id];
      const previous = checkedOf(old);
      if (previous === item.checked) return undefined;
      return { kind: "boolean", value: item.checked };
    }
    const text = storedText(item);
    if (current === undefined) {
      if (text === "") return undefined;
      return { kind: field.kind, value: text };
    }
    const old = current.cells[field.id];
    const previous =
      old === undefined || old.kind === "boolean" ? "" : old.value;
    if (text === previous) return undefined;
    if (text === "") return null;
    return { kind: field.kind, value: text };
  }

  function createCells(): Record<string, Cell> {
    const cells: Record<string, Cell> = {};
    for (const item of drafts) {
      const cell = cellOf(item);
      if (cell !== undefined && cell !== null) cells[item.field.id] = cell;
    }
    return cells;
  }

  function editCells(): Record<string, Cell | null> {
    const cells: Record<string, Cell | null> = {};
    for (const item of drafts) {
      const cell = cellOf(item);
      if (cell !== undefined) cells[item.field.id] = cell;
    }
    return cells;
  }

  const changed = $derived(
    base !== undefined && drafts.some((item) => cellOf(item) !== undefined),
  );

  function prepare() {
    const id = local(table.id);
    const key = newKey();
    const current = base;
    if (current === undefined) {
      const cells = createCells();
      return {
        started: Date.now(),
        send: () =>
          client.POST("/api/tables/v1/tables/{id}/rows", {
            params: { path: { id }, header: key },
            body: { cells },
            signal: ctx.signal,
          }),
      };
    }
    const cells = editCells();
    return {
      started: Date.now(),
      send: () =>
        client.PATCH("/api/tables/v1/tables/{id}/rows/{row}", {
          params: {
            path: { id, row: local(current.id) },
            header: { ...key, "If-Match": ifMatch(current.revision) },
          },
          body: { cells },
          signal: ctx.signal,
        }),
    };
  }

  function prepareDelete() {
    const current = base;
    if (current === undefined) throw new Error("No row to delete");
    const key = newKey();
    return {
      started: Date.now(),
      send: () =>
        client.DELETE("/api/tables/v1/tables/{id}/rows/{row}", {
          params: {
            path: { id: local(table.id), row: local(current.id) },
            header: { ...key, "If-Match": ifMatch(current.revision) },
          },
          signal: ctx.signal,
        }),
    };
  }

  let pending = $state.raw<ReturnType<typeof prepare>>();
  let pendingDelete = $state.raw<ReturnType<typeof prepareDelete>>();

  const without = (all: Record<string, string>, id: string) =>
    Object.fromEntries(Object.entries(all).filter(([key]) => key !== id));

  function clearNewer(id: string) {
    if (newer[id] === undefined) return;
    newer = without(newer, id);
  }

  async function save() {
    if (busy || removing || reloading || conflict) return;
    failed = "";
    refused = undefined;
    if (base !== undefined && pending === undefined && !changed) {
      onclose();
      return;
    }
    if (base === undefined && pending && tooOldToRepeat(pending.started)) {
      pending = undefined;
      failed = t.row.tooOld;
      return;
    }
    if (pending === undefined) {
      mistyped = Object.fromEntries(
        drafts.flatMap((item) => {
          const problem = problemOf(item);
          return problem === undefined ? [] : [[item.field.id, problem]];
        }),
      );
      if (Object.keys(mistyped).length > 0) return;
    }
    const request = pending ?? (pending = prepare());
    busy = true;
    try {
      const { data } = await request.send();
      if (!alive || ctx.signal.aborted) return;
      pending = undefined;
      ondone({ kind: "saved", row: data });
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        failed = t.noAnswer;
      } else if (isDenied(problem)) {
        pending = undefined;
        ondenied(problem);
      } else if (problem.status === 412) {
        pending = undefined;
        conflict = true;
        newer = {};
        failed = t.row.conflict;
      } else if (!unanswered(error)) {
        pending = undefined;
        refused = problem;
        const details = problem.errors.map(({ detail }) => detail).join(" ");
        failed = details !== "" ? details : (problem.detail ?? problem.title);
      } else {
        failed = t.notConfirmed;
      }
    } finally {
      if (alive) busy = false;
    }
  }

  function rebase(fresh: Row) {
    const old = base;
    if (old === undefined) return;
    const hints: Record<string, string> = {};
    for (const item of drafts) {
      const before = old.cells[item.field.id];
      const after = fresh.cells[item.field.id];
      if (item.field.kind === "boolean") {
        const was = checkedOf(before);
        const now = checkedOf(after);
        if (item.checked === was) item.checked = now;
        else if (now !== was && item.checked !== now)
          hints[item.field.id] = t.row.nowChecked(now);
      } else {
        const was = textOf(before);
        const now = textOf(after);
        if (item.text === was) item.text = now;
        else if (now !== was && item.text !== now)
          hints[item.field.id] = t.row.nowValue(displayCell(after));
      }
    }
    drafts = [...drafts];
    base = fresh;
    newer = hints;
    pending = undefined;
    conflict = false;
    failed = "";
    refused = undefined;
  }

  async function reload() {
    const current = base;
    if (current === undefined || reloading || busy || removing) return;
    reloading = true;
    failed = "";
    refused = undefined;
    try {
      const { data } = await client.GET(
        "/api/tables/v1/tables/{id}/rows/{row}",
        {
          params: {
            path: { id: local(table.id), row: local(current.id) },
          },
          signal: ctx.signal,
        },
      );
      if (!alive || ctx.signal.aborted) return;
      rebase(data);
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = problemFrom(error, t.row.reloadFailed);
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

  async function remove() {
    if (base === undefined || removing || busy || reloading || conflict) return;
    removing = true;
    failed = "";
    refused = undefined;
    const request = pendingDelete ?? (pendingDelete = prepareDelete());
    try {
      await request.send();
      if (!alive || ctx.signal.aborted) return;
      pendingDelete = undefined;
      ondone({ kind: "deleted", id: base.id });
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        failed = t.row.removeNoAnswer;
      } else if (isDenied(problem)) {
        pendingDelete = undefined;
        ondenied(problem);
      } else if (problem.status === 412) {
        pendingDelete = undefined;
        conflict = true;
        confirming = false;
        newer = {};
        failed = t.row.removeConflict;
      } else if (unanswered(error)) {
        failed = t.row.removeNotConfirmed;
      } else {
        pendingDelete = undefined;
        failed = problem.detail ?? problem.title;
      }
    } finally {
      if (alive) removing = false;
    }
  }

  const fieldError = (id: string) =>
    refused?.errors.find(
      ({ pointer }) =>
        pointer === `/cells/${id}` || pointer === `/cells/${id}/value`,
    )?.detail;

  onDestroy(() => {
    alive = false;
  });
</script>

<Dialog
  locked={busy || removing || reloading}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  title={base === undefined ? t.row.create : t.row.title}
  description={confirming
    ? undefined
    : !editable
      ? base === undefined
        ? t.row.cannotAdd
        : t.row.cannotChange
      : base === undefined
        ? t.row.fillIn
        : t.row.edit}
>
  {#if confirming}
    <p role="alert">{t.row.removeAsk}</p>
  {:else}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <fieldset
        disabled={!editable ||
          busy ||
          pending !== undefined ||
          reloading ||
          removing}
      >
        <div class="fields">
          {#each drafts as item (item.field.id)}
            {#if item.field.kind === "boolean"}
              <Checkbox
                label={item.field.name}
                {...newer[item.field.id] === undefined
                  ? {}
                  : { description: newer[item.field.id] }}
                bind:checked={item.checked}
                onchange={() => {
                  clearNewer(item.field.id);
                }}
              />
            {:else}
              <TextField
                label={item.field.name}
                type={item.field.kind === "date" ? "date" : "text"}
                inputmode={item.field.kind === "decimal"
                  ? "decimal"
                  : undefined}
                autocomplete="off"
                description={newer[item.field.id]}
                bind:value={item.text}
                error={mistyped[item.field.id] ?? fieldError(item.field.id)}
                oninput={() => {
                  mistyped = without(mistyped, item.field.id);
                  clearNewer(item.field.id);
                }}
              />
            {/if}
          {/each}
        </div>
      </fieldset>
    </form>
  {/if}
  {#if failed}<p role="alert">{failed}</p>{/if}
  {#snippet actions()}
    {#if confirming}
      <Button
        disabled={removing}
        onclick={() => {
          confirming = false;
          failed = "";
        }}
      >
        {t.row.keep}
      </Button>
      <Button
        variant="danger"
        loading={removing}
        disabled={busy || reloading || conflict}
        onclick={() => void remove()}
      >
        {pendingDelete && !removing ? t.buttons.tryAgain : t.row.removeAction}
      </Button>
    {:else}
      <Button
        disabled={busy || removing || reloading}
        onclick={() => {
          onclose();
        }}
      >
        {base !== undefined && editable ? t.buttons.cancel : t.buttons.close}
      </Button>
      {#if conflict}
        <Button
          variant="primary"
          loading={reloading}
          disabled={busy || removing}
          onclick={() => void reload()}
        >
          {t.buttons.reload}
        </Button>
      {:else}
        {#if base !== undefined && editable}
          <Button
            disabled={busy || pending !== undefined || removing || reloading}
            onclick={() => {
              confirming = true;
              failed = "";
            }}
          >
            {t.row.remove}
          </Button>
        {/if}
        {#if editable}
          <Button
            variant="primary"
            loading={busy || removing || reloading}
            disabled={pending === undefined && base !== undefined && !changed}
            onclick={() => void save()}
          >
            {pending && !busy
              ? t.buttons.tryAgain
              : base === undefined
                ? t.row.add
                : t.buttons.save}
          </Button>
        {/if}
      {/if}
    {/if}
  {/snippet}
</Dialog>

<style>
  .fields {
    display: grid;
    gap: var(--space-3);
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
