<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    Icon,
    LineHeights,
    ListView,
    Menu,
    Toolbar,
    type MenuItem,
    type Point,
  } from "@stube/ui";
  import { onDestroy, tick } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { allowed } from "./api.ts";
  import { eachInParallel } from "./moves.ts";
  import type { Entry, PlaceView } from "./places.ts";
  import { filesTexts } from "./texts/files.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { trashTexts } from "./texts/trash.ts";
  import {
    RestoreKeys,
    deniedRestoreText,
    restoreEntries,
    restoreErrorMessage,
    restoredMessage,
  } from "./trash-restore.ts";

  let {
    ctx,
    place,
    home,
    onopen,
  }: {
    ctx: ModuleContext;
    place: PlaceView;
    /** The root folder of the person's own space. */
    home?: string | undefined;
    onopen: (entry: Entry) => void;
  } = $props();

  const { places } = filesTexts();
  const { open: openWord } = filesTexts().actions;
  const w = frameTexts();
  const t = trashTexts();
  const id = $props.id();

  /** The server calls the person's own space "Home" in the path of what is in the trash. */
  function detailOf({ detail, originalAncestorIds: above }: Entry): string {
    const below = detail.indexOf("/");
    return home !== undefined && above?.[0] === home && below >= 0
      ? places.home + detail.slice(below)
      : detail;
  }
  const isTrash = $derived(place.key === "trash");
  const keys = new RestoreKeys();
  const lifetime = new AbortController();
  const aborted = (): boolean => lifetime.signal.aborted;
  let host: HTMLElement | undefined = $state();
  /** What a line of text needs now; more when the text is large. */
  let body = $state(0);
  let meta = $state(0);
  let selected = $state.raw<readonly string[]>([]);
  let removed = $state.raw<ReadonlySet<string>>(new Set());
  let busy = $state(false);
  let asked = $state.raw<{
    target: string;
    ids: readonly string[];
    at: Point;
  } | null>(null);
  let may = $state.raw<Record<string, "yes" | "no" | "failed">>({});
  const pending = new SvelteSet<string>();

  onDestroy(() => {
    lifetime.abort();
  });

  const entries = $derived(
    place.entries.filter((entry) => !removed.has(entry.id)),
  );
  const canRestore = (entry: Entry): boolean => may[entry.id] === "yes";
  const selectedEntries = $derived(
    entries.filter((entry) => selected.includes(entry.id)),
  );
  const chosen = $derived(selectedEntries.filter(canRestore));
  const allAllowed = $derived(
    selectedEntries.length > 0 && chosen.length === selectedEntries.length,
  );
  const failed = $derived(
    selectedEntries.filter((entry) => may[entry.id] === "failed"),
  );
  const denied = $derived(
    selectedEntries.filter((entry) => may[entry.id] === "no"),
  );
  const askedEntries = $derived(
    entries.filter((entry) => asked?.ids.includes(entry.id) ?? false),
  );
  const askedTarget = $derived(
    entries.find((entry) => entry.id === asked?.target),
  );
  const showSelection = $derived(
    isTrash &&
      selectedEntries.length > 0 &&
      (allAllowed || failed.length > 0 || denied.length > 0),
  );
  const selectionText = $derived.by(() => {
    if (allAllowed) return w.summary.selected(chosen.length);
    const deniedText = deniedRestoreText(
      selectedEntries.length,
      denied.length,
      t,
    );
    if (deniedText) return deniedText;
    return t.unchecked(selectedEntries.length === 1);
  });

  $effect(() => {
    const ids = new Set(entries.map((entry) => entry.id));
    if (selected.some((key) => !ids.has(key)))
      selected = selected.filter((key) => ids.has(key));
  });
  $effect(() => {
    if (!isTrash) return;
    check(selectedEntries);
  });

  function check(items: readonly Entry[]): void {
    if (!isTrash) return;
    const todo = items.filter(
      (entry) => may[entry.id] === undefined && !pending.has(entry.id),
    );
    if (todo.length === 0) return;
    for (const entry of todo) pending.add(entry.id);
    const signal = AbortSignal.any([ctx.signal, lifetime.signal]);
    void eachInParallel(
      todo,
      async (entry) => {
        const yes = await allowed(ctx.api, "delete", entry.id, signal);
        pending.delete(entry.id);
        if (!signal.aborted) may = { ...may, [entry.id]: yes ? "yes" : "no" };
      },
      signal,
      (entry) => {
        pending.delete(entry.id);
        if (!signal.aborted) may = { ...may, [entry.id]: "failed" };
      },
    );
  }

  function retryPermission(items: readonly Entry[]): void {
    const skip = new Set(items.map((entry) => entry.id));
    const next: Record<string, "yes" | "no" | "failed"> = {};
    for (const [id, value] of Object.entries(may))
      if (!skip.has(id)) next[id] = value;
    for (const id of skip) pending.delete(id);
    may = next;
  }

  const trashMenuItems = $derived.by((): MenuItem[] => {
    const targets = askedEntries;
    if (targets.length === 0) return [];
    const failedTargets = targets.filter((entry) => may[entry.id] === "failed");
    if (targets.every(canRestore))
      return [
        {
          id: "restore",
          label: t.restore,
          icon: "undo",
          disabled: busy,
          onselect: () => {
            void restore(targets);
          },
        },
      ];
    if (failedTargets.length > 0)
      return [
        {
          id: "retry",
          label: w.tryAgain,
          disabled: busy,
          onselect: () => {
            retryPermission(failedTargets);
            check(failedTargets);
          },
        },
      ];
    if (
      targets.some(
        (entry) => may[entry.id] === undefined || pending.has(entry.id),
      )
    )
      return [
        {
          id: "checking",
          label: t.checking,
          disabled: true,
          onselect: () => undefined,
        },
      ];
    const deniedCount = targets.filter(
      (entry) => may[entry.id] === "no",
    ).length;
    const label =
      deniedRestoreText(targets.length, deniedCount, t) ?? t.denied(2, 2);
    return [
      {
        id: "denied",
        label,
        disabled: true,
        onselect: () => undefined,
      },
    ];
  });
  const menuItems = $derived(
    isTrash
      ? trashMenuItems
      : askedEntries.flatMap((entry) =>
          entry.opens
            ? [
                {
                  id: "open",
                  label: openWord,
                  hint: "Enter",
                  onselect: () => {
                    onopen(entry);
                  },
                },
              ]
            : [],
        ),
  );
  const menuLabel = $derived(
    isTrash
      ? w.actionsFor(
          askedEntries.length === 1 ? askedTarget?.name : undefined,
          askedEntries.length,
        )
      : w.actionsFor(askedEntries[0]?.name ?? "", 1),
  );

  function activeNow(): Element | null {
    const root = host?.getRootNode();
    return root instanceof Document || root instanceof ShadowRoot
      ? root.activeElement
      : document.activeElement;
  }

  async function restore(items: readonly Entry[]): Promise<void> {
    if (busy) return;
    const targets = items.filter(
      (entry) => !removed.has(entry.id) && canRestore(entry),
    );
    if (targets.length === 0) return;
    busy = true;
    try {
      const result = await restoreEntries(
        ctx.api,
        targets,
        keys,
        AbortSignal.any([ctx.signal, lifetime.signal]),
      );
      if (aborted() || ctx.signal.aborted) return;
      const goneIds = new Set([
        ...result.restored.map(({ entry }) => entry.id),
        ...result.gone.map(({ entry }) => entry.id),
      ]);
      if (goneIds.size > 0) {
        removed = new Set([...removed, ...goneIds]);
        selected = selected.filter((key) => !goneIds.has(key));
      }
      const ok = restoredMessage(result.restored, t);
      if (ok) ctx.toast(ok);
      const errors = restoreErrorMessage(
        result.gone,
        result.failed,
        result.skipped,
        t,
      );
      if (errors) ctx.toast(errors, { kind: "error" });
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

  function askMenu(entry: Entry, at: Point): boolean {
    if (!isTrash) {
      if (!entry.opens) return false;
      asked = { target: entry.id, ids: [entry.id], at };
      return true;
    }
    const found = selected.includes(entry.id) ? selectedEntries : [entry];
    if (found.length === 0) return false;
    if (found.some((candidate) => may[candidate.id] === "no")) return false;
    asked = {
      target: entry.id,
      ids: found.map((candidate) => candidate.id),
      at,
    };
    check(found);
    return true;
  }

  function onkey(event: KeyboardEvent): void {
    if (event.key === "Escape" && selected.length > 0) {
      event.preventDefault();
      selected = [];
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
    <LineHeights bind:body bind:meta />
    <ListView
      label={place.title}
      items={entries}
      key={(entry: Entry) => entry.id}
      textOf={(entry: Entry) => entry.name}
      selection={isTrash ? "multiple" : "single"}
      bind:selected
      onactivate={onopen}
      onkey={isTrash ? onkey : undefined}
      onmenu={(entry: Entry, at: Point) => askMenu(entry, at)}
      rowHeight={Math.max(56, body + meta + 16)}
      more={place.more}
      onmore={place.onmore}
      {empty}
    >
      {#snippet row(entry: Entry)}
        <div class="row" data-entry={entry.id}>
          <Icon name={entry.icon} />
          <span class="text">
            <span class="name">{entry.name}</span>
            <span class="detail">{detailOf(entry)}</span>
          </span>
          <span class="meta">{entry.meta}</span>
        </div>
      {/snippet}
    </ListView>
  </div>
  {#if showSelection}
    <div class="selection">
      <Toolbar label={t.selection}>
        <span class="count">{selectionText}</span>
        {#if allAllowed}
          <Button
            size="sm"
            variant="primary"
            loading={busy}
            onclick={() => {
              void restore(chosen);
            }}
          >
            {t.restore}
          </Button>
        {/if}
        {#if failed.length > 0}
          <Button
            size="sm"
            variant="secondary"
            onclick={() => {
              retryPermission(failed);
            }}
          >
            {w.tryAgain}
          </Button>
        {/if}
      </Toolbar>
    </div>
  {/if}
</div>
<Menu
  id="{id}-entry"
  label={menuLabel}
  items={menuItems}
  at={menuItems.length > 0 ? (asked?.at ?? null) : null}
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
