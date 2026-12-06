<script lang="ts">
  import { EmptyState, Icon, ListView } from "@stube/ui";
  import type { Entry, PlaceView } from "./places.ts";

  let {
    place,
    onopen,
  }: {
    place: PlaceView;
    onopen: (entry: Entry) => void;
  } = $props();
</script>

{#snippet empty()}
  <EmptyState
    icon="folder"
    title={place.empty.title}
    description={place.empty.description}
  />
{/snippet}

<ListView
  label={place.title}
  items={place.entries}
  key={(entry: Entry) => entry.id}
  textOf={(entry: Entry) => entry.name}
  onactivate={onopen}
  rowHeight={56}
  {empty}
>
  {#snippet row(entry: Entry)}
    <div class="row" data-entry={entry.id}>
      <Icon name={entry.icon} />
      <span class="text">
        <span class="name">{entry.name}</span>
        <span class="detail">{entry.detail}</span>
      </span>
      <span class="meta">{entry.meta}</span>
    </div>
  {/snippet}
</ListView>

<style>
  .row {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
  }

  .text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .name,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .detail,
  .meta {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
