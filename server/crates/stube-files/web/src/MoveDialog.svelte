<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { untrack } from "svelte";
  import { type FileNode, type Space, allowed } from "./api.ts";
  import FolderPicker from "./FolderPicker.svelte";
  import { MoveKeys, eachInParallel, moveItems, refusal } from "./moves.ts";
  import { frameTexts } from "./texts/frame.ts";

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

  const w = frameTexts();
  /** The folders from a space's root down to the one shown; null shows the spaces. */
  let path = $state.raw<readonly FileNode[] | null>(null);
  /** What the picker found out about the folder shown. */
  let listingFailed = $state(false);
  let canAdd = $state<boolean | undefined>();
  /** What the caller may do, as far as asked: `delete` on every item. */
  let sourcesDenied = $state<FileNode | undefined>();
  let failure = $state<string | undefined>();
  let busy = $state(false);
  /** The attempt in progress, kept while the same destination is tried again. */
  let keys: MoveKeys | null = null;
  /** Counts openings, so an answer from an earlier one is ignored. */
  let opening = 0;

  const destination = $derived(path?.at(-1));
  const movingIds = $derived(new Set(items.map((item) => item.id)));

  /** Why "Move here" is unavailable, or undefined. */
  const reason = $derived.by((): string | undefined => {
    if (!destination || !path) return w.move.choose;
    if (listingFailed)
      return w.unopened(labelOf(destination));
    const refused = refusal(
      destination,
      path.slice(0, -1),
      items,
      from.id,
      labelOf,
      w.refused,
    );
    if (refused) return refused;
    if (sourcesDenied)
      return w.move.notItem(sourcesDenied.name);
    if (canAdd === false)
      return w.move.notInto(labelOf(destination));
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
    keys = null;
    const mine = opening;
    // Only to disable the button early, so the first of a long selection are enough; the server
    // decides when the move is sent.
    const checked = untrack(() => items.slice(0, 50));
    void eachInParallel(
      checked,
      async (item) => {
        if (await allowed(api, "delete", item.id, signal)) return;
        if (mine === opening) sourcesDenied ??= item;
      },
      signal,
    );
  });

  /** A new destination is a new attempt: the last failure does not carry over. */
  function choose(next: readonly FileNode[] | null): void {
    path = next;
    failure = undefined;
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
        w,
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
  title={w.move.title}
  description={w.move.from(items[0]?.name, items.length, labelOf(from))}
  {onclose}
>
  <div class="move">
    <FolderPicker
      {api}
      {signal}
      {spaces}
      {labelOf}
      {showHidden}
      bind:path={() => path, choose}
      bind:listingFailed
      bind:canAdd
      disabled={movingIds}
      {busy}
      {reason}
    />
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
      {w.cancel}
    </Button>
    <Button
      variant="primary"
      disabled={reason !== undefined}
      loading={busy}
      onclick={() => {
        void submit();
      }}
    >
      {failure ? w.tryAgain : w.move.here}
    </Button>
  {/snippet}
</Dialog>

<style>
  .move {
    display: grid;
    gap: var(--space-3);
  }
  .failure {
    margin: 0;
    color: var(--danger);
  }
</style>
