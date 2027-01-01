<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { newKey } from "../api.ts";
  import { notesTexts } from "../texts/notes.ts";
  import { type Entry, type Moved, type Notebook, moveNote } from "./api.ts";
  import type { MovedNote } from "./moved.ts";
  import { type Tree, titleOf } from "./tree.ts";

  /** Puts a note into another folder of its notebook, and says before what that does to links. */
  let {
    ctx,
    note,
    book,
    tree,
    open = $bindable(),
    onmoved,
  }: {
    ctx: ModuleContext;
    note: Entry;
    book: Notebook;
    tree: Tree;
    open: boolean;
    onmoved: (moved: MovedNote) => void;
  } = $props();

  /** As many names as a phone shows without scrolling far. */
  const NAMES = 8;
  const t = notesTexts();
  let folder = $state<string>();
  let would = $state.raw<Moved>();
  let failure = $state<string>();
  let busy = $state(false);
  let asked = 0;
  let result: MovedNote | undefined;
  /** One key for each folder, so a second press after a lost answer moves once. */
  let sent = { folder: "", alone: false, key: "" };

  const folders = $derived(
    [{ id: book.id, path: book.name }, ...tree.folders].filter(
      ({ id }) => id !== note.parent,
    ),
  );
  const options = $derived(
    folders.map(({ id, path }) => ({ value: id, label: path })),
  );
  /** Too many notes would change, so only the note itself can be moved. */
  const alone = $derived(would?.too_many_links ?? false);
  const kept = $derived(would && !alone ? would.kept : []);
  const says = $derived.by(() => {
    if (!would) return undefined;
    if (alone) return t.move.tooMany(would.not_changed);
    if (!would.links_checked) return t.move.unchecked;
    if (!would.changed) return undefined;
    return t.move.will(would.changed, book.shared);
  });
  onDestroy(() => {
    asked += 1;
  });

  /** Asks what the move would change. Without an answer the dialog works all the same. */
  async function look(parent: string): Promise<void> {
    asked += 1;
    const mine = asked;
    would = undefined;
    failure = undefined;
    const found = await moveNote(
      ctx.api,
      note.id,
      { parent, dry_run: true },
      newKey(),
      ctx.signal,
    ).catch(() => undefined);
    if (mine === asked) would = found;
  }

  /** Called once the dialog has given the focus back, so that Undo keeps it. */
  function tell(): void {
    if (result) onmoved(result);
    result = undefined;
  }

  async function move(): Promise<void> {
    const parent = folder;
    if (parent === undefined || busy) return;
    const only = alone;
    if (sent.folder !== parent || sent.alone !== only)
      sent = { folder: parent, alone: only, key: newKey() };
    busy = true;
    failure = undefined;
    try {
      const done = await moveNote(
        ctx.api,
        note.id,
        only ? { parent, change_links: false } : { parent },
        sent.key,
        ctx.signal,
      );
      const name = folders.find(({ id }) => id === parent)?.path ?? book.name;
      result = { note, book: book.id, folder: name, done, alone: only };
      if (open) open = false;
      else tell();
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = t.problem(error);
      // A refusal is kept for its key, and would be given again.
      if (problem.status < 500) sent = { folder: "", alone: false, key: "" };
      // Sent before the count was there: the next press moves only the note.
      if (problem.type === "urn:stube:problem:files:too-many-links")
        await look(parent);
      failure = problem.detail ?? problem.title;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open
  title={t.move.title}
  description={titleOf(note.name)}
  onclose={tell}
>
  <div class="move">
    {#if options.length}
      <Select
        label={t.move.folder}
        {options}
        placeholder={t.move.choose}
        bind:value={folder}
        disabled={busy}
        onchange={(id: string) => void look(id)}
      />
    {:else}
      <p>{t.move.noFolder}</p>
    {/if}
    <div class="says" role="status">
      {#if says}<p>{says}</p>{/if}
      {#if kept.length}
        <p>{t.move.broken}</p>
        <ul>
          {#each kept.slice(0, NAMES) as one (one.id)}
            <li>{titleOf(one.name)}</li>
          {/each}
        </ul>
        {#if (would?.not_changed ?? 0) > NAMES}
          <p>{t.move.more((would?.not_changed ?? 0) - NAMES)}</p>
        {/if}
      {/if}
    </div>
    {#if failure}<p class="failure" role="alert">{failure}</p>{/if}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {t.cancel}
    </Button>
    <Button
      variant="primary"
      disabled={folder === undefined}
      loading={busy}
      onclick={() => void move()}
    >
      {alone ? t.move.only : t.move.move}
    </Button>
  {/snippet}
</Dialog>

<style>
  .move,
  .says {
    display: grid;
    gap: var(--space-3);
  }
  p,
  ul {
    margin: 0;
    overflow-wrap: anywhere;
  }
  ul {
    padding-inline-start: var(--space-5);
  }
  .failure {
    color: var(--danger);
  }
</style>
