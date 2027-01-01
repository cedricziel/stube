<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Icon } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import {
    type FileNode,
    type Space,
    allowed,
    getNode,
    listFolders,
    toProblem,
  } from "./api.ts";
  import { pathLabels } from "./shared-space.ts";
  import { dialogTexts } from "./texts/dialogs.ts";
  import { frameTexts } from "./texts/frame.ts";

  let {
    api,
    signal,
    spaces,
    labelOf,
    showHidden,
    path = $bindable(),
    disabled = new Set<string>(),
    busy = false,
    reason,
    listingFailed = $bindable(false),
    canAdd = $bindable(),
  }: {
    api: ApiAccess;
    /** Aborts when the window closes. */
    signal: AbortSignal;
    spaces: readonly Space[];
    labelOf: (node: FileNode) => string;
    showHidden: boolean;
    /** The folders from a space's root down to the one shown; null shows the spaces. */
    path: readonly FileNode[] | null;
    /** Folders that cannot be opened, such as the ones being moved. */
    disabled?: ReadonlySet<string>;
    /** Freezes the navigation while the caller acts on the destination. */
    busy?: boolean;
    /** Why the destination is unavailable, shown beside it. */
    reason?: string | undefined;
    /** Whether the shown folder's subfolders could not be read. */
    listingFailed?: boolean;
    /** Whether the caller may add to the shown folder; undefined until the server has said. */
    canAdd?: boolean | undefined;
  } = $props();

  const t = dialogTexts();
  const { unread } = frameTexts();
  type Listing =
    | { readonly kind: "loading" }
    | { readonly kind: "failed"; readonly message: string }
    | { readonly kind: "ready"; readonly folders: readonly FileNode[] };
  let listing = $state.raw<Listing>(
    untrack(() =>
      path === null ? { kind: "ready", folders: [] } : { kind: "loading" },
    ),
  );
  /** What the caller may do per folder shown, as far as asked: `edit`. */
  let editable = $state.raw<Readonly<Record<string, boolean>>>({});
  let list: HTMLElement | undefined = $state();
  let focusNext = false;
  /** Aborts requests of this picker once it is gone, so a late answer changes nothing. */
  const gone = new AbortController();
  $effect(() => () => {
    gone.abort();
  });

  const destination = $derived(path?.at(-1));
  const where = $derived(
    path ? pathLabels(path, labelOf).join(" / ") : t.spaces,
  );

  $effect.pre(() => {
    listingFailed = listing.kind === "failed";
    canAdd = destination ? editable[destination.id] : undefined;
  });

  // The shown folder's subfolders, and whether the caller may add to it.
  $effect(() => {
    if (!destination) return;
    const id = destination.id;
    const leave = new AbortController();
    const stop = AbortSignal.any([signal, gone.signal, leave.signal]);
    listing = { kind: "loading" };
    listFolders(api, id, stop).then(
      (children) => {
        if (stop.aborted) return;
        listing = {
          kind: "ready",
          folders: children.filter(
            (node) => showHidden || !node.name.startsWith("."),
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
          listing = {
            kind: "failed",
            message: t.unread(toProblem(error, unread).title),
          };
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

  /** A new destination is a new attempt: the caller's last failure does not carry over. */
  function goto(next: readonly FileNode[] | null): void {
    if (!next) listing = { kind: "ready", folders: [] };
    path = next;
    focusNext = true;
  }

  function up(): void {
    goto(path && path.length > 1 ? path.slice(0, -1) : null);
  }

  async function enterSpace(space: Space): Promise<void> {
    const request = { kind: "loading" } as const;
    listing = request;
    const current = () =>
      !signal.aborted && !gone.signal.aborted && listing === request;
    try {
      const root = await getNode(api, space.root, signal);
      if (current()) goto([root]);
    } catch (error) {
      if (current())
        listing = {
          kind: "failed",
          message: t.unread(toProblem(error, unread).title),
        };
    }
  }
</script>

<div class="picker">
  <p class="where" role="status">
    <span class="label">{t.destination}</span>
    <strong>{where}</strong>
    {#if reason && path}<span class="reason">{reason}</span>{/if}
  </p>
  {#if path && (path.length > 1 || spaces.length > 1)}
    <div class="up">
      <Button variant="quiet" disabled={busy} onclick={up}>{t.up}</Button>
    </div>
  {/if}
  <div class="folders" bind:this={list}>
    {#if path === null}
      {#if listing.kind === "loading"}
        <p class="note" role="status">{t.openingSpace}</p>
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
          <Icon name="folder" size="sm" />{space.name ?? t.home}
        </button>
      {/each}
    {:else if listing.kind === "loading"}
      <p class="note">{t.loading}</p>
    {:else if listing.kind === "failed"}
      <p class="note">{listing.message}</p>
    {:else if listing.folders.length === 0}
      <p class="note">{t.noFolders}</p>
    {:else}
      {#each listing.folders as folder (folder.id)}
        <button
          type="button"
          data-dest
          disabled={busy || disabled.has(folder.id)}
          onclick={() => {
            if (path) goto([...path, folder]);
          }}
        >
          <Icon name="folder" size="sm" />{folder.name}
        </button>
      {/each}
    {/if}
  </div>
</div>

<style>
  .picker {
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
