<script lang="ts">
  import { EmptyState, Icon, ListView, Menu, type Point } from "@stube/ui";
  import type { Entry, PlaceView } from "./places.ts";

  let {
    place,
    onopen,
  }: {
    place: PlaceView;
    onopen: (entry: Entry) => void;
  } = $props();

  const id = $props.id();
  let asked = $state.raw<{ entry: Entry; at: Point } | null>(null);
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
  onmenu={(entry: Entry, at: Point) => {
    if (!entry.opens) return false;
    asked = { entry, at };
    return true;
  }}
  rowHeight={56}
  more={place.more}
  onmore={place.onmore}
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
<Menu
  id="{id}-entry"
  label="Actions for {asked?.entry.name ?? ''}"
  items={[
    {
      id: "open",
      label: "Open",
      hint: "Enter",
      onselect: () => {
        if (asked) onopen(asked.entry);
      },
    },
  ]}
  at={asked?.at ?? null}
  ontoggle={(opened: boolean) => {
    if (!opened) asked = null;
  }}
/>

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
