<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    ListView,
    Menu,
    Toolbar,
    type Point,
  } from "@stube/ui";
  import { onDestroy, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { allowed } from "./api.ts";
  import type { Entry, PlaceView } from "./places.ts";
  import {
    RestoreKeys,
    failedMessage,
    goneMessage,
    restoreEntry,
    restoredMessage,
  } from "./trash-restore.ts";

  let {
    ctx,
    place,
    onopen,
  }: {
    ctx: ModuleContext;
    place: PlaceView;
    onopen: (entry: Entry) => void;
  } = $props();

  const id = $props.id();
  const isTrash = $derived(place.key === "trash");
  const keys = new RestoreKeys();
  const lifetime = new AbortController();
  const aborted = (): boolean => lifetime.signal.aborted;
  let host: HTMLElement | undefined = $state();
  let asked = $state.raw<{ entry: Entry; at: Point } | null>(null);
  let selected = $state.raw<readonly string[]>([]);
  let removed = $state.raw<ReadonlySet<string>>(new Set());
  let busy = $state(false);
  let may = $state.raw<Record<string, "yes" | "no" | "failed">>({});
  const pending = new SvelteSet<string>();

  onDestroy(() => {
    lifetime.abort();
  });

  const entries = $derived(
    place.entries.filter((entry) => !removed.has(entry.id)),
  );
  const selectedEntries = $derived(
    entries.filter((entry) => selected.includes(entry.id)),
  );
  const one = $derived(
    selectedEntries.length === 1 ? selectedEntries[0] : undefined,
  );
  const ready = $derived(one !== undefined && may[one.id] === "yes");
  const checkFailed = $derived(one !== undefined && may[one.id] === "failed");
  const denied = $derived(one !== undefined && may[one.id] === "no");
  $effect(() => {
    const ids = new Set(entries.map((entry) => entry.id));
    if (selected.some((key) => !ids.has(key)))
      selected = selected.filter((key) => ids.has(key));
  });
  $effect(() => {
    if (!isTrash) return;
    for (const entry of selectedEntries) {
      if (may[entry.id] !== undefined || pending.has(entry.id)) continue;
      pending.add(entry.id);
      const signal = AbortSignal.any([ctx.signal, lifetime.signal]);
      void allowed(ctx.api, "delete", entry.id, signal).then(
        (yes) => {
          pending.delete(entry.id);
          if (!signal.aborted) may = { ...may, [entry.id]: yes ? "yes" : "no" };
        },
        () => {
          pending.delete(entry.id);
          if (!signal.aborted) may = { ...may, [entry.id]: "failed" };
        },
      );
    }
  });

  function retryPermission(): void {
    if (!one) return;
    const { id } = one;
    const next: Record<string, "yes" | "no" | "failed"> = {};
    for (const [key, value] of Object.entries(may))
      if (key !== id) next[key] = value;
    pending.delete(id);
    may = next;
  }

  function activeNow(): Element | null {
    const root = host?.getRootNode();
    return root instanceof Document || root instanceof ShadowRoot
      ? root.activeElement
      : document.activeElement;
  }

  async function restore(entry: Entry): Promise<void> {
    if (busy || may[entry.id] !== "yes" || removed.has(entry.id)) return;
    busy = true;
    try {
      const result = await restoreEntry(
        ctx.api,
        entry,
        keys,
        AbortSignal.any([ctx.signal, lifetime.signal]),
      );
      if (result.kind === "cancelled" || aborted() || ctx.signal.aborted)
        return;
      if (result.kind === "restored") {
        removed = new Set([...removed, entry.id]);
        selected = selected.filter((key) => key !== entry.id);
        ctx.toast(restoredMessage(result.item));
      } else {
        if (result.kind === "gone") {
          removed = new Set([...removed, entry.id]);
          selected = selected.filter((key) => key !== entry.id);
        }
        ctx.toast(
          result.kind === "gone"
            ? goneMessage(entry)
            : failedMessage(entry, result.error),
          { kind: "error" },
        );
      }
      await tick();
      if (aborted()) return;
      const active = activeNow();
      if (active === null || active === document.body || active === host) {
        const target =
          host?.querySelector<HTMLElement>("[role=listbox]") ?? host;
        target?.focus({ preventScroll: true });
      }
    } finally {
      if (!aborted()) busy = false;
    }
  }
</script>

{#snippet empty()}
  <EmptyState
    icon="folder"
    title={place.empty.title}
    description={place.empty.description}
  />
{/snippet}

<div class="place" role="presentation" tabindex="-1" bind:this={host}>
  <div class="list">
    <ListView
      label={place.title}
      items={entries}
      key={(entry: Entry) => entry.id}
      textOf={(entry: Entry) => entry.name}
      selection="single"
      bind:selected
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
  </div>
  {#if isTrash && ready && one}
    <div class="selection">
      <Toolbar label="Trash selection">
        <span class="count">1 selected</span>
        <Button
          size="sm"
          variant="primary"
          loading={busy}
          onclick={() => {
            void restore(one);
          }}
        >
          Restore
        </Button>
      </Toolbar>
    </div>
  {:else if isTrash && checkFailed}
    <div class="selection">
      <Toolbar label="Trash selection">
        <span class="count">
          Couldn't check whether you can restore this item.
        </span>
        <Button size="sm" variant="secondary" onclick={retryPermission}>
          Try again
        </Button>
      </Toolbar>
    </div>
  {:else if isTrash && denied}
    <div class="selection">
      <Toolbar label="Trash selection">
        <span class="count">You can’t restore this item.</span>
      </Toolbar>
    </div>
  {/if}
</div>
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
  .place {
    display: flex;
    flex-direction: column;
    block-size: 100%;
    min-block-size: 0;
  }

  .place:focus {
    outline: none;
  }

  .list {
    flex: 1;
    min-block-size: 0;
  }

  .selection {
    flex: none;
    padding: var(--space-2) var(--space-3);
    border-block-start: 1px solid var(--line);
  }

  .selection :global(.toolbar) {
    justify-content: space-between;
  }

  .count {
    color: var(--ink-muted);
    font: var(--type-meta);
  }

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
