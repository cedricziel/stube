<script lang="ts">
  import { Table, type TableColumn, type TableSort } from "../src/index.ts";

  interface Row {
    key: string;
    name: string;
  }

  const rows: Row[] = [{ key: "a", name: "Alpha" }];
  const columns: TableColumn<Row>[] = [
    { id: "name", header: "Name", render: (row) => row.name, priority: 1 },
  ];
  let sort: TableSort = $state(null);
</script>

{#snippet cell(column: TableColumn<Row>, row: Row)}
  <em data-testid="rich-cell">{column.id}:{row.name}</em>
{/snippet}

{#snippet actions(row: Row)}
  <button type="button" aria-label="Open {row.name}">Open</button>
{/snippet}

<Table
  label="Things"
  {columns}
  {rows}
  {sort}
  onSortChange={(value: TableSort) => (sort = value)}
  rowKey={(row: Row) => row.key}
  summary={{ scope: "Total of 1 loaded", cells: { name: "Alpha" } }}
  {cell}
  {actions}
  actionHeader="Manage"
/>
