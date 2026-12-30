<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    EmptyState,
    ProblemView,
    Select,
    Spinner,
    Table,
    TextField,
    tooOldToRepeat,
    unanswered,
    type TableColumn,
    type TableSort,
  } from "@stube/ui";
  import {
    clientOf,
    isDenied,
    local,
    newKey,
    problemFrom,
    type Field,
    type HouseholdApp,
    type PublicationState,
    type Row,
    type RowDone,
    type Table as TableRecord,
  } from "./client.ts";
  import { displayCell, kindLabel, rowSummary } from "./model.ts";
  import {
    checkFilter,
    hasQuery,
    rowParams,
    type AppliedFilter,
  } from "./query.ts";
  import ExportDialog from "./ExportDialog.svelte";
  import PublishDialog from "./PublishDialog.svelte";
  import RowDialog from "./RowDialog.svelte";
  import SchemaDialog from "./SchemaDialog.svelte";
  import ShareDialog from "./ShareDialog.svelte";

  type SchemaMode =
    | { kind: "rename-table" }
    | { kind: "add-field" }
    | { kind: "rename-field"; field: Field };

  let {
    ctx,
    table,
    publication,
    onupdate,
    onpublished,
    onunpublished,
    onpublicationretry,
    onlost,
    refreshing,
    refreshKey,
    onrefresh,
  }: {
    ctx: ModuleContext;
    table: TableRecord;
    publication: PublicationState;
    onupdate: (table: TableRecord) => void;
    onpublished: (app: HouseholdApp) => void;
    onunpublished: (app: HouseholdApp) => void;
    onpublicationretry: () => void;
    onlost: (problem: ProblemError) => void;
    refreshing: boolean;
    refreshKey: number;
    onrefresh: () => void;
  } = $props();

  const client = untrack(() => clientOf(ctx));
  let rows = $state.raw<Row[]>();
  let nextCursor = $state.raw<string | null>(null);
  let rowsLoading = $state(true);
  let loadingMore = $state(false);
  let moreFailed = $state(false);
  let rowsProblem = $state.raw<ProblemError>();
  let readProblem = $state("");
  let opening = $state<string>();
  let editor = $state.raw<{ row: Row | undefined }>();
  let schema = $state.raw<SchemaMode>();
  let sharing = $state(false);
  let publishing = $state(false);
  let confirmRemove = $state(false);
  let removing = $state(false);
  let removeFailed = $state("");
  let pendingRemove = $state.raw<ReturnType<typeof prepareRemove>>();
  let exporting = $state(false);
  let columnsOpen = $state(false);
  let filterFieldId = $state("");
  let filterText = $state("");
  let filterError = $state("");
  let appliedFilter = $state.raw<AppliedFilter | null>(null);
  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  let sort = $state.raw<TableSort>(null);
  let alive = true;
  let generation = 0;
  let seenRefresh = untrack(() => refreshKey);

  $effect(() => {
    const next = refreshKey;
    if (next === seenRefresh) return;
    seenRefresh = next;
    void loadRows();
  });

  $effect(() => {
    if (table.role === "owner") return;
    if (columnsOpen) columnsOpen = false;
    if (schema !== undefined) schema = undefined;
    if (sharing) sharing = false;
    if (publishing) publishing = false;
    confirmRemove = false;
    pendingRemove = undefined;
    removeFailed = "";
  });

  $effect(() => {
    if (publication.kind === "ready" && publication.app === null) {
      confirmRemove = false;
      pendingRemove = undefined;
    }
  });

  const owner = $derived(table.role === "owner");
  const writer = $derived(table.role !== "reader");
  const queried = $derived(hasQuery(table.fields, appliedFilter, sort));
  const filterField = $derived(
    table.fields.find((field) => field.id === filterFieldId),
  );
  const fieldOptions = $derived(
    table.fields.map((field) => ({ value: field.id, label: field.name })),
  );
  const sortOptions = $derived([
    { value: "", label: "Default order" },
    ...fieldOptions,
  ]);
  const directionOptions = [
    { value: "ascending", label: "Ascending" },
    { value: "descending", label: "Descending" },
  ] as const;
  const columns = $derived<TableColumn<Row>[]>(
    table.fields.map((field, index) => ({
      id: field.id,
      header: field.name,
      priority: index === 0 ? 1 : 99,
      render: (row: Row) => displayCell(row.cells[field.id]),
    })),
  );

  function clearFilterTimer() {
    if (filterTimer === undefined) return;
    clearTimeout(filterTimer);
    filterTimer = undefined;
  }

  function changeSort(next: TableSort) {
    sort = next;
    void loadRows();
  }

  function applyFilter(next: AppliedFilter | null) {
    const previous = appliedFilter;
    if (previous?.field === next?.field && previous?.value === next?.value)
      return;
    appliedFilter = next;
    void loadRows();
  }

  function chooseFilterField(fieldId: string | undefined) {
    clearFilterTimer();
    filterFieldId = fieldId ?? "";
    filterText = "";
    filterError = "";
    if (appliedFilter !== null) applyFilter(null);
  }

  function inputFilter(raw: string) {
    filterText = raw;
    clearFilterTimer();
    const check = checkFilter(table.fields, filterFieldId, raw);
    if (check.kind === "invalid") {
      filterError = check.message;
      return;
    }
    filterError = "";
    filterTimer = setTimeout(() => {
      filterTimer = undefined;
      const next = checkFilter(table.fields, filterFieldId, filterText);
      if (next.kind === "ready") applyFilter(next.filter);
      else if (next.kind === "none") applyFilter(null);
    }, 250);
  }

  function clearFilter() {
    clearFilterTimer();
    filterFieldId = "";
    filterText = "";
    filterError = "";
    if (appliedFilter !== null) applyFilter(null);
  }

  function chooseSortColumn(column: string) {
    changeSort(
      column === ""
        ? null
        : { column, direction: sort?.direction ?? "ascending" },
    );
  }

  function chooseSortDirection(direction: "ascending" | "descending") {
    if (sort !== null) changeSort({ ...sort, direction });
  }

  async function loadRows(reset = true) {
    const current = reset ? ++generation : generation;
    if (reset) {
      rowsLoading = true;
      rowsProblem = undefined;
      moreFailed = false;
      loadingMore = false;
      nextCursor = null;
      rows = [];
    } else {
      if (!nextCursor || loadingMore) return;
      loadingMore = true;
      moreFailed = false;
    }
    const cursor = reset ? null : nextCursor;
    try {
      const { data } = await client.GET("/api/tables/v1/tables/{id}/rows", {
        params: {
          path: { id: local(table.id) },
          query: rowParams(table.fields, appliedFilter, sort, cursor),
        },
        signal: ctx.signal,
      });
      if (!alive || current !== generation || ctx.signal.aborted) return;
      if (reset) {
        rows = data.items;
        nextCursor = data.next_cursor;
      } else {
        const seen = new Set((rows ?? []).map((row) => row.id));
        rows = [
          ...(rows ?? []),
          ...data.items.filter((row) => !seen.has(row.id)),
        ];
        nextCursor = data.next_cursor;
      }
    } catch (error) {
      if (!alive || current !== generation || ctx.signal.aborted) return;
      const next = problemFrom(
        error,
        reset ? "Could not load rows" : "Could not load more rows",
      );
      if (isDenied(next)) {
        onlost(next);
        return;
      }
      if (reset) rowsProblem = next;
      else moreFailed = true;
    } finally {
      if (alive && current === generation) {
        if (reset) rowsLoading = false;
        else loadingMore = false;
      }
    }
  }

  async function openRow(row: Row) {
    if (opening !== undefined) return;
    opening = row.id;
    readProblem = "";
    try {
      const { data } = await client.GET(
        "/api/tables/v1/tables/{id}/rows/{row}",
        {
          params: {
            path: { id: local(table.id), row: local(row.id) },
          },
          signal: ctx.signal,
        },
      );
      if (!alive || ctx.signal.aborted) return;
      editor = { row: data };
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const next = problemFrom(error, "Could not open the row");
      if (isDenied(next)) onlost(next);
      else readProblem = next.detail ?? next.title;
    } finally {
      if (opening === row.id) opening = undefined;
    }
  }

  function rowDone(done: RowDone) {
    editor = undefined;
    if (queried) {
      void loadRows();
      return;
    }
    if (done.kind === "saved") {
      if (rows?.some((row) => row.id === done.row.id))
        rows = rows.map((row) => (row.id === done.row.id ? done.row : row));
      else rows = [...(rows ?? []), done.row];
    } else {
      rows = rows?.filter((row) => row.id !== done.id) ?? [];
    }
  }

  function schemaDone(next: TableRecord) {
    schema = undefined;
    onupdate(next);
  }

  function prepareRemove(app: HouseholdApp) {
    const id = local(app.id);
    const header = newKey();
    return {
      appId: app.id,
      started: Date.now(),
      send: () =>
        client.DELETE("/api/tables/v1/apps/{id}", {
          params: { path: { id }, header },
          signal: ctx.signal,
        }),
    };
  }

  async function removeApp() {
    const app = publication.kind === "ready" ? publication.app : null;
    if (!owner || app === null || removing) return;
    if (pendingRemove && pendingRemove.appId !== app.id)
      pendingRemove = undefined;
    if (pendingRemove && tooOldToRepeat(pendingRemove.started)) {
      pendingRemove = undefined;
      removeFailed =
        "This removal is too old to repeat. Check the published apps before trying again.";
      return;
    }
    const request = pendingRemove ?? (pendingRemove = prepareRemove(app));
    removing = true;
    removeFailed = "";
    try {
      const { data } = await request.send();
      if (!alive || ctx.signal.aborted) return;
      pendingRemove = undefined;
      removeFailed = "";
      confirmRemove = false;
      onunpublished(data);
    } catch (error) {
      if (!alive || ctx.signal.aborted) return;
      const problem = error instanceof ProblemError ? error : undefined;
      if (problem === undefined) {
        removeFailed =
          "Could not confirm the removal. Try again. It is removed only once.";
      } else if (isDenied(problem)) {
        pendingRemove = undefined;
        onlost(problem);
      } else if (!unanswered(problem)) {
        pendingRemove = undefined;
        const details = problem.errors.map(({ detail }) => detail).join(" ");
        removeFailed =
          details !== "" ? details : (problem.detail ?? problem.title);
      } else {
        removeFailed =
          "Could not confirm the removal. Try again. It is removed only once.";
      }
    } finally {
      if (alive) removing = false;
    }
  }

  onMount(() => {
    alive = true;
    void loadRows();
    return () => {
      alive = false;
      generation++;
      clearFilterTimer();
      editor = undefined;
      schema = undefined;
      sharing = false;
      publishing = false;
      exporting = false;
      pendingRemove = undefined;
    };
  });
</script>

<div class="view">
  <header class="head">
    <div class="heading">
      <Button
        variant="quiet"
        size="sm"
        onclick={() => {
          ctx.navigate("/");
        }}
      >
        All tables
      </Button>
      <h2>{table.title}</h2>
    </div>
    <div class="actions">
      <Button
        variant="quiet"
        loading={refreshing}
        onclick={() => {
          onrefresh();
        }}
      >
        Refresh
      </Button>
      <Button
        variant="quiet"
        onclick={() => {
          exporting = true;
        }}
      >
        Export
      </Button>
      {#if owner && table.fields.length > 0}
        <Button
          variant="quiet"
          aria-expanded={columnsOpen}
          aria-controls="table-columns"
          onclick={() => {
            columnsOpen = !columnsOpen;
          }}
        >
          Columns
        </Button>
      {/if}
      {#if owner}
        <Button
          onclick={() => {
            schema = { kind: "rename-table" };
          }}
        >
          Rename table
        </Button>
        <Button
          onclick={() => {
            sharing = true;
          }}
        >
          Share
        </Button>
        {#if publication.kind === "unknown"}
          <Spinner size="sm" label="Checking published apps" />
        {:else if publication.kind === "failed"}
          <Button variant="quiet" onclick={onpublicationretry}>
            Check published apps again
          </Button>
        {:else if publication.app}
          <Button
            variant="quiet"
            aria-label={`Remove app “${publication.app.name}”`}
            onclick={() => {
              removeFailed = "";
              confirmRemove = true;
            }}
          >
            Remove app
          </Button>
        {:else}
          <Button
            variant="quiet"
            onclick={() => {
              publishing = true;
            }}
          >
            Publish as app
          </Button>
        {/if}
      {/if}
      {#if writer}
        <Button
          variant="primary"
          onclick={() => {
            editor = { row: undefined };
          }}
        >
          New row
        </Button>
      {/if}
    </div>
  </header>

  {#if owner}
    <section
      class="schema"
      id="table-columns"
      aria-label="Columns"
      hidden={table.fields.length > 0 && !columnsOpen}
    >
      <div class="schema-head">
        <h3>Columns</h3>
        <Button
          size="sm"
          onclick={() => {
            columnsOpen = true;
            schema = { kind: "add-field" };
          }}
        >
          Add column
        </Button>
      </div>
      {#if table.fields.length === 0}
        <p class="muted">Add columns before entering rows.</p>
      {:else}
        <ul class="fields" aria-label="Table columns">
          {#each table.fields as field (field.id)}
            <li>
              <span class="field-name">{field.name}</span>
              <span class="kind">{kindLabel(field.kind)}</span>
              <Button
                size="sm"
                variant="quiet"
                aria-label={`Rename ${field.name}`}
                onclick={() => {
                  schema = { kind: "rename-field", field };
                }}
              >
                Rename
              </Button>
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/if}

  {#if table.fields.length > 0}
    <search class="controls" aria-label="Filter and sort" role="search">
      <div class="filter">
        <Select
          label="Filter column"
          placeholder="Choose column"
          options={fieldOptions}
          value={filterFieldId || undefined}
          onchange={chooseFilterField}
        />
        <TextField
          label="Filter value"
          bind:value={filterText}
          type={filterField?.kind === "date" ? "date" : "text"}
          inputmode={filterField?.kind === "decimal" ? "decimal" : undefined}
          placeholder={filterField?.kind === "boolean"
            ? "true or false"
            : undefined}
          error={filterError || undefined}
          disabled={!filterField}
          autocomplete="off"
          oninput={(event: Event & { currentTarget: HTMLInputElement }) => {
            inputFilter(event.currentTarget.value);
          }}
        />
        <Button
          disabled={filterFieldId === "" &&
            filterText === "" &&
            appliedFilter === null}
          onclick={clearFilter}
        >
          Clear filter
        </Button>
      </div>
      <div class="compact-sort">
        <Select
          label="Sort by"
          options={sortOptions}
          value={sort?.column ?? ""}
          onchange={chooseSortColumn}
        />
        <Select
          label="Sort direction"
          options={directionOptions}
          value={sort?.direction ?? "ascending"}
          disabled={sort === null}
          onchange={chooseSortDirection}
        />
      </div>
    </search>
  {/if}

  {#if readProblem}<p role="alert" class="alert">{readProblem}</p>{/if}

  {#if rowsProblem}
    <ProblemView problem={rowsProblem} onretry={() => void loadRows()} />
  {:else}
    <Table
      label={table.title}
      {columns}
      rows={rows ?? []}
      {sort}
      onSortChange={changeSort}
      loading={rowsLoading || loadingMore}
      hasMore={nextCursor !== null && !moreFailed}
      onLoadMore={() => void loadRows(false)}
      rowKey={(row: Row) => row.id}
      actionHeader="Row"
    >
      {#snippet empty()}
        <EmptyState
          icon="grid"
          title="No rows yet"
          description={writer
            ? "Add a row to start this table."
            : "This table has no rows."}
        />
      {/snippet}
      {#snippet actions(row: Row)}
        <Button
          variant="quiet"
          loading={opening === row.id}
          aria-label={`Open row ${rowSummary(row, table.fields)}`}
          onclick={() => void openRow(row)}
        >
          Open
        </Button>
      {/snippet}
    </Table>
  {/if}
  {#if moreFailed}
    <div class="more">
      <p role="alert">The rest of the rows could not be loaded.</p>
      <Button
        onclick={() => {
          moreFailed = false;
          void loadRows(false);
        }}
      >
        Try again
      </Button>
    </div>
  {/if}

  {#if editor}
    <RowDialog
      {ctx}
      {table}
      row={editor.row}
      ondone={rowDone}
      ondenied={onlost}
      onclose={() => {
        editor = undefined;
      }}
    />
  {/if}
  {#if schema}
    <SchemaDialog
      {ctx}
      {table}
      mode={schema}
      ondone={schemaDone}
      ondenied={onlost}
      onclose={() => {
        schema = undefined;
      }}
    />
  {/if}
  {#if sharing && owner}
    <ShareDialog
      {ctx}
      {table}
      {onupdate}
      ondenied={onlost}
      onclose={() => {
        sharing = false;
      }}
    />
  {/if}
  {#if owner && confirmRemove && publication.kind === "ready" && publication.app}
    <Dialog
      bind:open={confirmRemove}
      locked={removing}
      title={`Remove app “${publication.app.name}”?`}
      description="The app disappears from launchers and its link stops working. The table and its sharing stay unchanged."
      onclose={() => {
        confirmRemove = false;
      }}
    >
      {#if removeFailed}<p role="alert" class="alert">{removeFailed}</p>{/if}
      {#snippet actions()}
        <Button
          disabled={removing}
          onclick={() => {
            confirmRemove = false;
          }}
        >
          Cancel
        </Button>
        <Button
          variant="danger"
          loading={removing}
          disabled={removing}
          onclick={() => void removeApp()}
        >
          {pendingRemove && !removing ? "Try again" : "Remove app"}
        </Button>
      {/snippet}
    </Dialog>
  {/if}
  {#if publishing && owner}
    <PublishDialog
      {ctx}
      {table}
      {onpublished}
      ondenied={onlost}
      onclose={() => {
        publishing = false;
      }}
    />
  {/if}
  {#if exporting}
    <ExportDialog
      {ctx}
      {table}
      ondenied={onlost}
      onclose={() => {
        exporting = false;
      }}
    />
  {/if}
</div>

<style>
  .view {
    box-sizing: border-box;
    display: grid;
    gap: var(--space-4);
    min-height: 100%;
    padding: var(--space-4);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  @media (max-width: 480px) {
    .view {
      padding-inline: var(--space-3);
    }
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }
  h2,
  h3,
  p {
    margin: 0;
  }
  h2 {
    overflow-wrap: anywhere;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  h3 {
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .actions,
  .schema-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .controls {
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  .filter {
    display: grid;
    grid-template-columns: minmax(8rem, 14rem) minmax(0, 1fr) auto;
    align-items: end;
    gap: var(--space-2);
    min-width: 0;
  }
  .compact-sort {
    display: none;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
    align-items: end;
    gap: var(--space-2);
    min-width: 0;
  }
  .controls :global(.field),
  .controls :global(.select) {
    min-width: 0;
  }
  @media (max-width: 720px) {
    .filter {
      grid-template-columns: minmax(0, 1fr);
    }
    .compact-sort {
      display: grid;
    }
  }
  .schema {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
  }
  .schema[hidden] {
    display: none;
  }
  .schema-head {
    justify-content: space-between;
  }
  .fields {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .fields li {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
  }
  .field-name {
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .kind,
  .muted {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .alert,
  .more p {
    color: var(--danger);
  }
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
</style>
