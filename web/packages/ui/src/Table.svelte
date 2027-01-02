<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { uiTexts } from "./texts/index.ts";
  import type { TableColumn, TableSort } from "./types.ts";

  const t = uiTexts();

  let {
    label,
    labelHidden = false,
    columns,
    rows,
    sort = null,
    onSortChange,
    filters = {},
    onFiltersChange,
    selection = [],
    onSelectionChange,
    summary,
    loading = false,
    empty,
    error,
    rowKey = (row: T) => String((row as Record<string, unknown>)["id"]),
    onLoadMore,
    hasMore = false,
    onExport,
    cell,
    actions,
    actionHeader = t.table.actions,
    onopen,
    openLabel,
    opening,
    fit = false,
  }: {
    label: string;
    /** For a screen whose heading right above names the table already; it is still read aloud. */
    labelHidden?: boolean;
    columns: readonly TableColumn<T>[];
    rows: readonly T[];
    sort?: TableSort;
    onSortChange?: (sort: TableSort) => void;
    filters?: Readonly<Record<string, string>>;
    onFiltersChange?: (filters: Record<string, string>) => void;
    selection?: readonly string[];
    onSelectionChange?: (keys: readonly string[]) => void;
    rowKey?: (row: T) => string;
    /** The totals; `scope` takes the place of the first column. */
    summary?: { scope: string; cells: Readonly<Record<string, string>> };
    loading?: boolean;
    empty?: Snippet;
    error?: Snippet;
    onLoadMore?: () => void;
    hasMore?: boolean;
    onExport?: () => void;
    /** A rich cell for every column; return `column.render(row)` for the text cells. */
    cell?: Snippet<[TableColumn<T>, T]>;
    /** A trailing cell per row for row-scoped actions; the table supplies the header. */
    actions?: Snippet<[T]>;
    /** The trailing column's header; only used with `actions`. */
    actionHeader?: string;
    /** Opens a row, at its first value and with the pointer anywhere on it. */
    onopen?: (row: T) => void;
    /** What the first value is called then, such as "Open row Drill"; it shows when that is empty. */
    openLabel?: (row: T) => string;
    /** The key of the row that is on its way. */
    opening?: string | undefined;
    /**
     * For a parent that is as wide as the table. Such a table cannot go by its own width, so it
     * keeps its columns in a wide window and scrolls in its frame.
     */
    fit?: boolean;
  } = $props();
  // Selection and the filter row only appear when the screen asks for them.
  const selectable = $derived(onSelectionChange !== undefined);
  const filterable = $derived(
    columns.some((column) => column.filter !== undefined),
  );
  const detailColumns = $derived(
    columns.filter((column) => (column.priority ?? 99) !== 1),
  );
  /** The totals of the columns that a narrow window hides, without those that have none. */
  const summaryDetails = $derived(
    detailColumns.filter((column) => summary?.cells[column.id] !== ""),
  );
  const span = $derived(
    columns.length + (selectable ? 1 : 0) + (actions ? 1 : 0),
  );
  let timer: ReturnType<typeof setTimeout>;
  let sentinel: HTMLElement;
  $effect(() => {
    if (!hasMore || !onLoadMore) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry?.isIntersecting) {
        onLoadMore();
      }
    });
    observer.observe(sentinel);
    return () => {
      observer.disconnect();
    };
  });
  function filter(id: string, value: string) {
    clearTimeout(timer);
    timer = setTimeout(
      () => onFiltersChange?.({ ...filters, [id]: value }),
      250,
    );
  }
  function toggleSort(id: string) {
    onSortChange?.(
      sort?.column === id
        ? {
            column: id,
            direction:
              sort.direction === "ascending" ? "descending" : "ascending",
          }
        : { column: id, direction: "ascending" },
    );
  }
  /** A pointer anywhere on a row does what its first value does, and gives it the focus. */
  function openAnywhere(body: HTMLElement) {
    const press = ({ target }: MouseEvent) => {
      if (!(target instanceof Element)) return;
      if (target.closest("button, a, input, label, select")) return;
      // They marked some words.
      if (getSelection()?.isCollapsed === false) return;
      const row = target.closest("tr");
      const first = row?.classList.contains("detail")
        ? row.previousElementSibling
        : row;
      const open = first?.querySelector<HTMLElement>("button.open");
      open?.focus();
      open?.click();
    };
    body.addEventListener("click", press);
    return () => {
      body.removeEventListener("click", press);
    };
  }
  function toggle(key: string) {
    onSelectionChange?.(
      selection.includes(key)
        ? selection.filter((item) => item !== key)
        : [...selection, key],
    );
  }
</script>

<section class={["frame", { fit }]} aria-label={label}>
  {#if selectable || filterable || onExport}<div class="actions">
      {#if selectable && selection.length}<span role="status">
          {t.table.selected(selection.length)}
        </span>{/if}
      {#if onExport}<button type="button" onclick={onExport}>
          {t.table.export}
        </button>{/if}
      {#if Object.values(filters).some(Boolean)}<button
          type="button"
          onclick={() => onFiltersChange?.({})}
        >
          {t.table.clearFilters}
        </button>{/if}
    </div>{/if}
  <div class="scroll">
    <table>
      <caption class={{ "visually-hidden": labelHidden }}>{label}</caption>
      <thead>
        <tr>
          {#if selectable}<th scope="col">{t.table.select}</th>{/if}
          {#each columns as column (column.id)}
            <th
              scope="col"
              aria-sort={sort?.column === column.id ? sort.direction : "none"}
              class="align-{column.align ?? 'start'}"
              data-priority={column.priority ?? 99}
            >
              {#if column.sortable !== false}<button
                  type="button"
                  onclick={() => {
                    toggleSort(column.id);
                  }}
                >
                  {column.header}{#if sort?.column === column.id}<Icon
                      name={sort.direction === "ascending"
                        ? "chevron-up"
                        : "chevron-down"}
                      size="sm"
                    />{/if}
                </button>{:else}{column.header}{/if}
            </th>
          {/each}
          {#if actions}<th scope="col" class="action">{actionHeader}</th>{/if}
        </tr>
        {#if filterable}<tr class="filters">
            {#if selectable}<td
              ></td>{/if}{#each columns as column (column.id)}<td
                data-priority={column.priority ?? 99}
              >
                {#if column.filter}<label>
                    <span class="visually-hidden">
                      {t.table.filter(column.header)}
                    </span><input
                      type={column.filter === "number" ? "number" : "search"}
                      value={filters[column.id] ?? ""}
                      oninput={(event) => {
                        filter(column.id, event.currentTarget.value);
                      }}
                    />
                  </label>{/if}
              </td>{/each}{#if actions}<td></td>{/if}
          </tr>{/if}
      </thead>
      <tbody {@attach openAnywhere}>
        {#if error}<tr>
            <td colspan={span}>{@render error()}</td>
          </tr>
        {:else if loading && rows.length === 0}<tr>
            <td colspan={span} aria-busy="true">{t.table.loading}</td>
          </tr>
        {:else if rows.length === 0}<tr>
            <td colspan={span}>
              {#if empty}{@render empty()}{:else}{t.table.none}{/if}
            </td>
          </tr>
        {:else}{#each rows as row (rowKey(row))}<tr class={{ opens: onopen }}>
              {#if selectable}<td>
                  <input
                    aria-label={t.table.selectRow}
                    type="checkbox"
                    checked={selection.includes(rowKey(row))}
                    onchange={() => {
                      toggle(rowKey(row));
                    }}
                  />
                </td>{/if}{#each columns as column, index (column.id)}<td
                  data-priority={column.priority ?? 99}
                  class="align-{column.align ?? 'start'}"
                >
                  {#if onopen && index === 0}
                    {const text = $derived(column.render(row))}
                    <button
                      type="button"
                      class="open"
                      aria-label={openLabel?.(row)}
                      aria-busy={opening === rowKey(row) || undefined}
                      onclick={() => {
                        onopen(row);
                      }}
                    >
                      {text || openLabel?.(row)}
                    </button>
                  {:else if cell}{@render cell(
                      column,
                      row,
                    )}{:else}{column.render(row)}{/if}
                </td>{/each}
              {#if actions}<td class="action">{@render actions(row)}</td>{/if}
            </tr>
            {#if detailColumns.length}
              <tr class={["detail", { opens: onopen }]}>
                <td colspan={span}>
                  <dl>
                    {#each detailColumns as column (column.id)}
                      <div>
                        <dt>{column.header}</dt>
                        <dd>
                          {#if cell}{@render cell(
                              column,
                              row,
                            )}{:else}{column.render(row)}{/if}
                        </dd>
                      </div>
                    {/each}
                  </dl>
                </td>
              </tr>
            {/if}{/each}{/if}
        {#if loading && rows.length > 0}<tr>
            <td colspan={span} aria-busy="true">{t.table.loadingMore}</td>
          </tr>{/if}
        <tr bind:this={sentinel} class="sentinel">
          <td colspan={span}>{hasMore ? t.table.loadingResults : ""}</td>
        </tr>
      </tbody>
      {#if summary}<tfoot>
          <tr>
            <th scope="row" colspan={selectable ? 2 : 1}>
              {summary.scope}
            </th>{#each columns.slice(1) as column (column.id)}<td
                data-priority={column.priority ?? 99}
                class="align-{column.align ?? 'start'}"
              >
                {summary.cells[column.id] ?? "0"}
              </td>{/each}{#if actions}<td></td>{/if}
          </tr>
          {#if summaryDetails.length}
            <tr class="detail">
              <td colspan={span}>
                <dl>
                  {#each summaryDetails as column (column.id)}
                    <div>
                      <dt>{column.header}</dt>
                      <dd>{summary.cells[column.id] ?? "0"}</dd>
                    </div>
                  {/each}
                </dl>
              </td>
            </tr>
          {/if}
        </tfoot>{/if}
    </table>
  </div>
</section>

<style>
  .frame {
    container: table / inline-size;
    min-width: 0;
    color: var(--ink);
    font: var(--type-body);
  }
  /* A container has no width of its own for a parent that asks for it. */
  .frame.fit {
    container: none;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-height: var(--control-lg);
  }
  button,
  input {
    font: inherit;
    color: inherit;
    background: var(--surface);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    min-height: var(--control-md);
    padding: 0 var(--space-2);
  }
  button:focus-visible,
  input:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  th button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    text-align: start;
  }
  .opens {
    cursor: pointer;
  }
  .opens:hover,
  .opens:hover + .detail,
  .opens:has(+ .detail:hover) {
    background: var(--surface-hover);
  }
  button.open {
    display: block;
    width: 100%;
    padding: 0;
    border: 0;
    background: none;
    font: var(--type-body-strong);
    text-align: inherit;
    overflow-wrap: anywhere;
    cursor: inherit;
  }
  .scroll {
    max-height: 100%;
    overflow: auto;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    text-align: start;
  }
  caption {
    text-align: start;
    font: var(--type-heading);
    padding: var(--space-2);
  }
  th,
  td {
    padding: var(--space-2);
    border-bottom: 1px solid var(--line);
  }
  thead {
    position: sticky;
    top: 0;
    background: var(--surface);
    z-index: 1;
  }
  tfoot {
    position: sticky;
    bottom: 0;
    background: var(--surface);
    font: var(--type-body-strong);
  }
  th {
    text-align: start;
  }
  /* Words of the screen and numbers: their column is never narrower than one of them. */
  thead th,
  .align-end,
  .action {
    overflow-wrap: break-word;
  }
  .align-end {
    text-align: end;
  }
  .align-center {
    text-align: center;
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .sentinel {
    height: var(--space-2);
  }
  .sentinel > td {
    border: 0;
  }
  .detail {
    display: none;
  }
  .detail dl {
    display: grid;
    gap: var(--space-1);
    margin: 0;
  }
  .detail dl div {
    display: flex;
    gap: var(--space-2);
    align-items: baseline;
  }
  .detail dt {
    font: var(--type-meta);
    color: var(--ink-muted);
  }
  .detail dd {
    margin: 0;
  }
  @media (max-width: 720px) {
    /* A label without a value says nothing. */
    .detail:has(dd:not(:empty)) {
      display: table-row;
    }
    .detail div:has(> dd:empty) {
      display: none;
    }
    /* One row, which opens as one. */
    .opens:has(+ .detail dd:not(:empty)) > td {
      border: 0;
    }
    th[data-priority]:not([data-priority="1"]),
    td[data-priority]:not([data-priority="1"]) {
      display: none;
    }
  }
  /* The same in a wider window where the table itself is narrow for its text: 360 pixels at the
     usual size, and twice that with text of twice the size. */
  @container table (inline-size < 24em) {
    .detail:has(dd:not(:empty)) {
      display: table-row;
    }
    .detail div:has(> dd:empty) {
      display: none;
    }
    /* One row, which opens as one. */
    .opens:has(+ .detail dd:not(:empty)) > td {
      border: 0;
    }
    th[data-priority]:not([data-priority="1"]),
    td[data-priority]:not([data-priority="1"]) {
      display: none;
    }
  }
  /* Large text on a small phone: not even the name and the action fit side by side. */
  @container table (inline-size < 14em) {
    table,
    caption,
    thead,
    tbody,
    tfoot,
    .detail:has(dd:not(:empty)),
    .detail > td {
      display: block;
    }
    tr:not(.detail) {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
    }
    tr {
      border-bottom: 1px solid var(--line);
    }
    .opens:has(+ .detail dd:not(:empty)) {
      border: 0;
    }
    th,
    td,
    .sentinel {
      border: 0;
    }
    .detail dl div {
      flex-wrap: wrap;
    }
    td:has(> .open) {
      flex: 1;
    }
    td.action {
      flex-basis: 100%;
      padding-top: 0;
    }
    /* Above the names it would name nothing. */
    th.action {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
</style>
