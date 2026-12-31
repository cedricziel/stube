<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Select } from "@stube/ui";
  import { saveCopy } from "../note-save.ts";
  import type { Notebook } from "./api.ts";
  import type { Draft } from "./desk.ts";
  import { titleOf } from "./tree.ts";

  /** Gives a person their own text back whose note they cannot open any more. */
  let {
    ctx,
    draft,
    books,
    open = $bindable(),
    ondone,
  }: {
    ctx: ModuleContext;
    draft: Draft;
    /** The notebooks the person may write in. */
    books: readonly Notebook[];
    open: boolean;
    /** The person has the text elsewhere, in the note `saved` or on the clipboard. */
    ondone: (saved?: { readonly book: string; readonly note: string }) => void;
  } = $props();

  let chosen = $state<string>();
  const book = $derived(chosen ?? books.find((one) => one.own)?.id ?? books[0]?.id);
  let busy = $state(false);
  let failure = $state("");

  async function copy(): Promise<void> {
    failure = "";
    try {
      await navigator.clipboard.writeText(draft.text);
    } catch {
      failure = "The text could not be copied. Select it here and copy it yourself.";
      return;
    }
    ctx.toast("Your text is copied. Paste it where you want to keep it.");
    ondone();
  }

  async function save(): Promise<void> {
    const parent = book;
    if (parent === undefined || busy) return;
    busy = true;
    failure = "";
    const { written, message, unsure, alone } = await saveCopy(ctx.api, { parent, name: draft.name, text: draft.text });
    busy = false;
    if (written?.copy) ondone({ book: parent, note: written.copy });
    else if (alone) failure = "You can't add notes to this notebook. Choose another one.";
    else failure = unsure ? "Stube didn't confirm it. Your text is still here. Try again." : message;
  }
</script>

<Dialog
  bind:open
  title="Your unsaved text"
  description={`You can't open the note ${titleOf(draft.name)} any more. This text is only on this device, until you copy or save it.`}
>
  <div class="rescue">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre tabindex="0" role="region" aria-label="Your text">{draft.text}</pre>
    {#if books.length}
      <Select
        label="Notebook for the new note"
        options={books.map(({ id, name }) => ({ value: id, label: name }))}
        bind:value={() => book, (id) => (chosen = id)}
        disabled={busy}
      />
    {/if}
    {#if failure}<p role="alert">{failure}</p>{/if}
  </div>
  {#snippet actions()}
    <Button variant="quiet" disabled={busy} onclick={() => (open = false)}>Later</Button>
    <Button disabled={busy} onclick={() => void copy()}>Copy text</Button>
    <Button variant="primary" disabled={book === undefined} loading={busy} onclick={() => void save()}>
      Save as a new note
    </Button>
  {/snippet}
</Dialog>

<style>
  .rescue {
    display: grid;
    gap: var(--space-3);
  }
  pre {
    max-block-size: 40vh;
    margin: 0;
    padding: var(--space-3);
    overflow: auto;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    font: var(--type-body);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  pre:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  p {
    margin: 0;
    color: var(--danger);
  }
</style>
