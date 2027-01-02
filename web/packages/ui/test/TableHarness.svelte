<script lang="ts">
  import { Table, type TableColumn } from "../src/index.ts";

  interface Row {
    id: string;
    name: string;
    count: number | null;
  }

  type Sort = { column: string; direction: "ascending" | "descending" } | null;

  const defaultRows: readonly Row[] = [
    { id: "a", name: "Alpha", count: 3 },
    { id: "b", name: "Beta", count: 1 },
  ];

  let {
    rows = defaultRows,
    loading = false,
    summary,
    customEmpty = false,
    onFiltersChange,
    onopen,
  }: {
    rows?: readonly Row[];
    loading?: boolean;
    summary?: { scope: string; cells: Readonly<Record<string, string>> };
    customEmpty?: boolean;
    onFiltersChange?: (filters: Record<string, string>) => void;
    onopen?: (row: Row) => void;
  } = $props();

  const columns: TableColumn<Row>[] = [
    {
      id: "name",
      header: "Name",
      sortable: true,
      filter: "text",
      render: (row) => row.name,
      priority: 1,
    },
    {
      id: "count",
      header: "Count",
      sortable: false,
      align: "end",
      render: (row) => (row.count === null ? "" : String(row.count)),
    },
  ];

  let selected: readonly string[] = $state([]);
  let sort: Sort = $state(null);
  let filters: Record<string, string> = $state({});
  let exported = $state(false);
</script>

{#snippet emptyState()}
  <span>No inventory yet</span>
{/snippet}

<Table
  label="Inventory"
  {columns}
  {rows}
  {sort}
  onSortChange={(value: Sort) => (sort = value)}
  {filters}
  onFiltersChange={(value: Record<string, string>) => {
    filters = value;
    onFiltersChange?.(value);
  }}
  {...summary ? { summary } : {}}
  {loading}
  {...onopen ? { onopen, openLabel: (row: Row) => `Open ${row.name}` } : {}}
  selection={selected}
  onSelectionChange={(value: readonly string[]) => (selected = value)}
  onExport={() => (exported = true)}
  {...customEmpty ? { empty: emptyState } : {}}
/>
{#if exported}<span>Exported</span>{/if}
