<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog, Icon } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import {
    type FileNode,
    type Space,
    allowed,
    getNode,
    listChildren,
    toProblem,
  } from "./api.ts";
  import { MoveKeys, moveItems, refusal } from "./moves.ts";

  let {
    open = $bindable(false),
    api,
    signal,
    items,
    from,
    trail,
    spaces,
    labelOf,
    showHidden,
    onmoved,
    onclose,
  }: {
    open?: boolean;
    api: ApiAccess;
    /** Aborts when the window closes. */
    signal: AbortSignal;
    /** What moves: the selected items still in `from`. */
    items: readonly FileNode[];
    /** The folder the items are in. */
    from: FileNode;
    /** From the space's root down to `from`; the dialog starts there. */
    trail: readonly FileNode[];
    spaces: readonly Space[];
    labelOf: (node: FileNode) => string;
    showHidden: boolean;
    /** Called with the ids that moved, as soon as some did, even if others failed. */
    onmoved: (ids: readonly string[], destination: FileNode) => void;
    /** Called after the dialog closes, however it closed. */
    onclose?: () => void;
  } = $props();

  /** The folders from a space's root down to the one shown; null shows the spaces. */
  let path = $state.raw<readonly FileNode[] | null>(null);
  type Listing =
    | { readonly kind: "loading" }
    | { readonly kind: "failed"; readonly message: string }
    | { readonly kind: "ready"; readonly folders: readonly FileNode[] };
  let listing = $state.raw<Listing>({ kind: "loading" });
  /** What the caller may do, as far as asked: `delete` on every item, `edit` per folder shown. */
  let sourcesDenied = $state<FileNode | undefined>();
  let editable = $state.raw<Readonly<Record<string, boolean>>>({});
  let failure = $state<string | undefined>();
  let busy = $state(false);
  /** The attempt in progress, kept while the same destination is tried again. */
  let keys: MoveKeys | null = null;
  /** Counts openings, so an answer from an earlier one is ignored. */
  let opening = 0;
  let list: HTMLElement | undefined = $state();
  let focusNext = false;

  const destination = $derived(path?.at(-1));
  const movingIds = $derived(new Set(items.map((item) => item.id)));
  const what = $derived(
    items.length === 1
      ? (items[0]?.name ?? "1 item")
      : `${String(items.length)} items`,
  );
  const where = $derived(path?.map(labelOf).join(" / ") ?? "Spaces");

  /** Why "Move here" is unavailable, or undefined. */
  const reason = $derived.by((): string | undefined => {
    if (!destination || !path) return "Choose a folder to move to.";
    if (listing.kind === "failed")
      return `${labelOf(destination)} could not be opened.`;
    const refused = refusal(
      destination,
      path.slice(0, -1),
      items,
      from.id,
      labelOf,
    );
    if (refused) return refused;
    if (sourcesDenied)
      return `You don't have permission to move ${sourcesDenied.name}.`;
    if (editable[destination.id] === false)
      return `You don't have permission to add items to ${labelOf(destination)}.`;
    return undefined;
  });

  // Each opening starts at the folder the items are in.
  $effect.pre(() => {
    if (!open) {
      opening += 1;
      busy = false;
      return;
    }
    path = untrack(() => trail);
    failure = undefined;
    sourcesDenied = undefined;
    editable = {};
    keys = null;
    const mine = opening;
    // Only to disable the button early; the server decides when the move is sent.
    const checked = untrack(() => items);
    void Promise.all(
      checked.map(async (item) =>
        (await allowed(api, "delete", item.id, signal)) ? undefined : item,
      ),
    ).then(
      (denied) => {
        if (mine === opening) sourcesDenied = denied.find(Boolean);
      },
      () => undefined,
    );
  });

  // The shown folder's subfolders, and whether the caller may add to it.
  $effect(() => {
    if (!open || !destination) return;
    const id = destination.id;
    const leave = new AbortController();
    const stop = AbortSignal.any([signal, leave.signal]);
    listing = { kind: "loading" };
    listChildren(api, id, stop).then(
      ({ items: children }) => {
        if (stop.aborted) return;
        listing = {
          kind: "ready",
          folders: children.filter(
            (node) =>
              node.kind === "folder" &&
              (showHidden || !node.name.startsWith(".")),
          ),
        };
        if (focusNext) {
          focusNext = false;
          void tick().then(() => {
            list?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
          });
        }
      },
      (error: unknown) => {
        if (!stop.aborted)
          listing = { kind: "failed", message: toProblem(error).title };
      },
    );
    if (!(id in untrack(() => editable)))
      allowed(api, "edit", id, stop).then(
        (yes) => {
          if (!stop.aborted) editable = { ...editable, [id]: yes };
        },
        () => undefined,
      );
    return () => {
      leave.abort();
    };
  });

  /** A new destination is a new attempt: the last failure and keys do not carry over. */
  function goto(next: readonly FileNode[] | null): void {
    if (!next) listing = { kind: "ready", folders: [] };
    path = next;
    failure = undefined;
    focusNext = true;
  }

  function up(): void {
    goto(path && path.length > 1 ? path.slice(0, -1) : null);
  }

  async function enterSpace(space: Space): Promise<void> {
    const mine = opening;
    const request = { kind: "loading" } as const;
    listing = request;
    const current = () =>
      mine === opening && !signal.aborted && listing === request;
    try {
      const root = await getNode(api, space.root, signal);
      if (current()) goto([root]);
    } catch (error) {
      if (current())
        listing = { kind: "failed", message: toProblem(error).title };
    }
  }

  async function submit(): Promise<void> {
    if (!destination || reason !== undefined || busy) return;
    const target = destination;
    if (keys?.destination !== target.id)
      keys = new MoveKeys(target.id);
    const mine = opening;
    busy = true;
    failure = undefined;
    try {
      const { moved, failure: text } = await moveItems(
        api,
        target.id,
        items,
        keys,
        signal,
      );
      // What moved is reported even when the dialog was closed meanwhile.
      if (moved.length > 0) onmoved(moved, target);
      if (mine !== opening || signal.aborted) return;
      if (text) failure = text;
      else open = false;
    } finally {
      if (mine === opening) busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title="Move to…"
  description="{what} from {labelOf(from)}"
  {onclose}
>
  <div class="move">
    <p class="where" role="status">
      <span class="label">Destination</span>
      <strong>{where}</strong>
      {#if reason && path}<span class="reason">{reason}</span>{/if}
    </p>
    {#if path && (path.length > 1 || spaces.length > 1)}
      <div class="up"><Button variant="quiet" disabled={busy} onclick={up}>Up</Button></div>
    {/if}
    <div class="folders" bind:this={list}>
      {#if path === null}
        {#if listing.kind === "loading"}
          <p class="note" role="status">Opening space…</p>
        {:else if listing.kind === "failed"}
          <p class="failure" role="alert">{listing.message}</p>
        {/if}
        {#each spaces as space (space.id)}
          <button
            type="button"
            data-dest
            onclick={() => {
              void enterSpace(space);
            }}
          >
            <Icon name="folder" size="sm" />{space.name ?? "Home"}
          </button>
        {/each}
      {:else if listing.kind === "loading"}
        <p class="note">Loading…</p>
      {:else if listing.kind === "failed"}
        <p class="note">{listing.message}</p>
      {:else if listing.folders.length === 0}
        <p class="note">No folders here.</p>
      {:else}
        {#each listing.folders as folder (folder.id)}
          <button
            type="button"
            data-dest
            disabled={busy || movingIds.has(folder.id)}
            onclick={() => {
              if (path) goto([...path, folder]);
            }}
          >
            <Icon name="folder" size="sm" />{folder.name}
          </button>
        {/each}
      {/if}
    </div>
    {#if failure}
      <p class="failure" role="alert">{failure}</p>
    {/if}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="primary"
      disabled={reason !== undefined}
      loading={busy}
      onclick={() => {
        void submit();
      }}
    >
      {failure ? "Try again" : "Move here"}
    </Button>
  {/snippet}
</Dialog>

<style>
  .move {
    display: grid;
    gap: var(--space-3);
  }
  .where {
    display: grid;
    gap: var(--space-1);
    margin: 0;
  }
  .up {
    justify-self: start;
  }
  .label,
  .reason,
  .note {
    color: var(--ink-muted);
  }
  .note {
    margin: 0;
    padding: var(--space-2) var(--space-3);
  }
  .folders {
    display: grid;
    align-content: start;
    gap: var(--space-1);
    max-block-size: min(40dvh, 20rem);
    overflow-y: auto;
  }
  .folders button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: var(--touch-target);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }
  .folders button:hover:not(:disabled),
  .folders button:focus-visible {
    outline: none;
    background: var(--surface-hover);
  }
  .folders button:disabled {
    color: var(--ink-disabled);
    cursor: not-allowed;
  }
  .failure {
    margin: 0;
    color: var(--danger);
  }
</style>
